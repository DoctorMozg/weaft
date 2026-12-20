//! Replay the local mz-knowledge hook on synthetic notes.
//!
//! Run on Linux with GNU timeout and the plugin's shell tools on PATH:
//! `cargo run -p weaft-targets --example replay_knowledge -- ../mozg-pipelines-weaft/plugins/mz-knowledge`.
//! The argument must identify a trusted checkout. The copied script runs as the current user.

use std::env;
use std::error::Error;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use weaft_targets::portable_hooks::{
    AdapterRequest, HookFailure, PatchOutcome, ReplayAdapter, RouteMode, render_after_file_change,
};

const ORIGINAL: &str = "---\ntag: '#AI Ethics'\ntype: article\ncreated: 2025/01/02\n---\nBody\n";
const NORMALIZED: &str =
    "---\ntype: article\ncreated: 2025-01-02\ntags:\n  - ai-ethics\nsource:\n---\nBody\n";
const UNSUPPORTED: &str = "---\ntag: '#Test' # comment\n---\nBody\n";
const PATCH: &str = "\
*** Begin Patch
*** Add File: new note.md
+synthetic
*** Update File: ./new note.md
@@
-synthetic
+changed
*** Update File: old.md
*** Move to: moved.md
@@
-old
+new
*** Delete File: deleted.md
*** Add File: templates/template.md
+synthetic
*** Add File: unsupported.md
+synthetic
*** Add File: ignored.txt
+synthetic
*** Add File: ../outside.md
+synthetic
*** End Patch";

struct ReplayDirectory(PathBuf);

impl ReplayDirectory {
    fn create() -> Result<Self, Box<dyn Error>> {
        let output = Command::new("mktemp")
            .arg("-d")
            .arg(env::temp_dir().join("weaft-knowledge.XXXXXXXX"))
            .output()?;
        if !output.status.success() {
            return Err(
                format!("mktemp failed: {}", String::from_utf8_lossy(&output.stderr)).into(),
            );
        }
        Ok(Self(PathBuf::from(
            String::from_utf8(output.stdout)?.trim_end(),
        )))
    }
}

impl Drop for ReplayDirectory {
    #[expect(
        clippy::print_stderr,
        reason = "report a failed temporary-directory cleanup"
    )]
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            std::eprintln!("could not remove {}: {error}", self.0.display());
        }
    }
}

fn prepare(source: &Path, temporary: &Path, vault: &Path) -> io::Result<()> {
    let installed = temporary.join("plugin");
    fs::create_dir_all(installed.join("scripts/lib"))?;
    for relative in [
        "scripts/frontmatter-normalize.sh",
        "scripts/lib/frontmatter-normalize.awk",
    ] {
        fs::copy(source.join(relative), installed.join(relative))?;
    }

    fs::create_dir(temporary.join("home"))?;
    fs::create_dir_all(vault.join(".obsidian"))?;
    fs::create_dir(vault.join(".mz"))?;
    fs::create_dir(vault.join("templates"))?;
    fs::write(
        vault.join(".obsidian/templates.json"),
        r#"{"folder":"templates"}"#,
    )?;
    fs::write(
        vault.join(".mz/vault-schema.yml"),
        "conventions:\n  tag_case: lower\n  key_order: schema\nnote_types:\n  article:\n    required: [type, created, tags, source]\n",
    )?;
    for relative in [
        "new note.md",
        "moved.md",
        "templates/template.md",
        "ignored.txt",
    ] {
        fs::write(vault.join(relative), ORIGINAL)?;
    }
    fs::write(vault.join("unsupported.md"), UNSUPPORTED)?;
    fs::write(temporary.join("outside.md"), ORIGINAL)
}

fn invoke(
    temporary: &Path,
    vault: &Path,
    path: &str,
    remaining: Duration,
) -> Result<Value, HookFailure> {
    let started = Instant::now();
    let run = || -> Result<_, Box<dyn Error>> {
        let plugin = temporary.join("plugin");
        let stdin = json!({"tool_input": {"file_path": vault.join(path)}}).to_string();
        let mut child = Command::new("timeout")
            .arg("--signal=KILL")
            .arg(format!("{:.9}s", remaining.as_secs_f64()))
            .arg(plugin.join("scripts/frontmatter-normalize.sh"))
            .env_clear()
            .env("PATH", env::var_os("PATH").ok_or("PATH is missing")?)
            .env("LC_ALL", "C")
            .env("HOME", temporary.join("home"))
            .env("TMPDIR", temporary)
            .env("OBSIDIAN_VAULT_PATH", vault)
            .env("CLAUDE_PLUGIN_ROOT", plugin)
            .current_dir(vault)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let input_result = child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(stdin.as_bytes());
        let output = child.wait_with_output()?;
        if output.status.success() {
            input_result?;
        }
        Ok(output)
    };
    let output = run().map_err(|error| HookFailure::HandlerFailed(error.to_string()))?;
    if started.elapsed() >= remaining {
        return Err(HookFailure::TimedOut);
    }
    if !output.status.success() {
        return Err(HookFailure::HandlerFailed(format!(
            "{path}: {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    if output.stdout.is_empty() {
        return Ok(json!({"version": 1}));
    }
    let response: Value =
        serde_json::from_slice(&output.stdout).map_err(|_| HookFailure::InvalidResponse)?;
    let native = &response["hookSpecificOutput"];
    if native["hookEventName"] != "PostToolUse" {
        return Err(HookFailure::InvalidResponse);
    }
    let context = native["additionalContext"]
        .as_str()
        .ok_or(HookFailure::InvalidResponse)?;
    Ok(json!({"version": 1, "context": context}))
}

#[expect(clippy::print_stdout, reason = "standalone example reports its checks")]
fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let source = PathBuf::from(
        args.next()
            .ok_or("pass the local mz-knowledge plugin path")?,
    );
    if args.next().is_some() {
        return Err("expected one mz-knowledge plugin path".into());
    }
    let temporary = ReplayDirectory::create()?;
    let root = temporary.0.canonicalize()?;
    let vault = root.join("vault");
    prepare(&source, &root, &vault)?;

    let adapter = render_after_file_change(&AdapterRequest {
        mode: RouteMode::Replay,
        host: "codex",
        matchers: &["Write", "Edit", "apply_patch"],
        handler: "frontmatter-normalize",
        timeout: Duration::from_secs(5),
    })?;
    let payload = json!({
        "cwd": vault,
        "hook_event_name": "PostToolUse",
        "tool_name": "apply_patch",
        "session_id": "knowledge-replay",
        "tool_use_id": "synthetic-edit",
        "tool_input": {"command": PATCH},
    });
    let failed = adapter.replay(&vault, &payload, PatchOutcome::Failed, |_, _| {
        panic!("failed patch invoked the knowledge hook")
    })?;
    assert_eq!(failed.native_response, json!({}));
    assert!(failed.failures.is_empty());
    let unknown = adapter.replay(&vault, &payload, PatchOutcome::Unknown, |_, _| {
        panic!("unknown patch outcome invoked the knowledge hook")
    });
    assert!(unknown.is_err());

    replay_success(&adapter, &root, &vault, &payload)?;
    verify_files(&root, &vault)?;
    verify_process_failures(&root, &vault)?;
    println!(
        "Knowledge hook replay passed (rewrites, skips, ordered context, idempotence, failures, and timeout)"
    );
    Ok(())
}

fn replay_success(
    adapter: &ReplayAdapter,
    root: &Path,
    vault: &Path,
    payload: &Value,
) -> Result<(), Box<dyn Error>> {
    let mut visited = Vec::new();
    let result = adapter.replay(
        vault,
        payload,
        PatchOutcome::Succeeded,
        |input, remaining| {
            let path = input["path"].as_str().expect("portable path");
            assert_eq!(input["version"], 1);
            assert_eq!(input["event"], "after_file_change");
            visited.push(path.to_owned());
            invoke(root, vault, path, remaining)
        },
    )?;
    assert_eq!(
        visited,
        [
            "new note.md",
            "moved.md",
            "templates/template.md",
            "unsupported.md"
        ]
    );
    assert!(result.failures.is_empty(), "{:?}", result.failures);
    let context = "frontmatter-normalize: tag -> tags list, created -> 2025-01-02, added source, reordered keys to the schema in";
    assert_eq!(
        result.native_response,
        json!({"hookSpecificOutput": {
            "hookEventName": "PostToolUse",
            "additionalContext": format!(
                "{context} new note.md. Re-read it before editing.\n\n{context} moved.md. Re-read it before editing."
            ),
        }})
    );

    let repeated = adapter.replay(
        vault,
        payload,
        PatchOutcome::Succeeded,
        |input, remaining| {
            invoke(
                root,
                vault,
                input["path"].as_str().expect("portable path"),
                remaining,
            )
        },
    )?;
    assert_eq!(repeated.native_response, json!({}));
    assert!(repeated.failures.is_empty(), "{:?}", repeated.failures);
    Ok(())
}

fn verify_files(root: &Path, vault: &Path) -> io::Result<()> {
    for path in ["new note.md", "moved.md"] {
        assert_eq!(fs::read_to_string(vault.join(path))?, NORMALIZED, "{path}");
    }
    for path in ["templates/template.md", "ignored.txt", "../outside.md"] {
        assert_eq!(fs::read_to_string(vault.join(path))?, ORIGINAL, "{path}");
    }
    assert_eq!(
        fs::read_to_string(vault.join("unsupported.md"))?,
        UNSUPPORTED
    );
    assert!(!vault.join("deleted.md").exists());
    assert!(!vault.join("old.md").exists());
    assert_eq!(fs::read_dir(root.join("home"))?.count(), 0);
    Ok(())
}

// Replace only the disposable copy after exercising the real normalizer.
fn verify_process_failures(root: &Path, vault: &Path) -> io::Result<()> {
    let script = root.join("plugin/scripts/frontmatter-normalize.sh");
    fs::write(&script, "#!/bin/sh\nexit 12\n")?;
    assert!(matches!(
        invoke(root, vault, "moved.md", Duration::from_secs(1)),
        Err(HookFailure::HandlerFailed(_))
    ));
    fs::write(&script, "#!/bin/sh\ntrap '' TERM\nexec sleep 5\n")?;
    let started = Instant::now();
    assert_eq!(
        invoke(root, vault, "moved.md", Duration::from_millis(50)),
        Err(HookFailure::TimedOut)
    );
    assert!(started.elapsed() < Duration::from_secs(1));
    Ok(())
}
