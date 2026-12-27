//! Structured plugin hooks through directory build, host ZIP, preview, compiler lint and tokens
//! (ADR-0027 D6, ADR-0028 D7).

mod embedded_lint_and_stale_hooks;
mod failed_route_hosts;
mod hook_file_modes;
#[cfg(unix)]
mod linked_destinations;
mod native_files;
mod package_pointers;
mod project_scope_and_tokens;
mod replacement_routes;
mod republication_and_adapters;
mod retired_packages;
mod route_error_levels;
mod stale_codex_packages;
mod stale_source_removal;

use serde_json::Value;

use std::collections::BTreeMap;

use std::fs;

use std::path::{Path, PathBuf};

use std::process::Output;

use crate::support::Scratch;
use crate::support::zip::files::{Inventory, write};

use crate::support::weaft;
use crate::support::zip::read_stored_zip;

const BOTH: &str = "claude-code, codex";

const HOSTS: [&str; 2] = ["claude-code", "codex"];

const MEMO_HOOKS: &str = "plugins/memo/hooks/hooks.json";

const PLUGIN_INFO: &str = "version: 1.0.0\ndescription: Memory hooks.\nauthor: {name: Fixture}\n";

const SCRIPT: &str = "#!/bin/sh\nexit 0\n";

const NOTICE: &str = "warning[WLH005 hook-route]: ";

const FAILURE: &str = "error[WLH006 hook-translation-failed]: ";

const REPLACE_SAME: &str = r#"{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Write",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh",
            "timeout": 30,
            "targets": {
              "codex": {
                "replace": {
                  "event": "PostToolUse",
                  "matcher": "apply_patch",
                  "handler": {
                    "type": "command",
                    "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/patch-normalize.sh",
                    "timeout": 30
                  }
                }
              }
            }
          }
        ]
      }
    ]
  }
}
"#;

/// A plugin collection in a scratch directory, driven through the real `weaft` binary.
struct Collection {
    scratch: Scratch,
}

impl Collection {
    fn new(hosts: &str, lint: &str) -> Self {
        let collection = Self {
            scratch: Scratch::new(),
        };
        collection.manifest(hosts, lint);
        collection
    }

    fn manifest(&self, hosts: &str, lint: &str) {
        self.write(
            "weaft.yaml",
            format!(
                "name: hook-fixture\nversion: 0.1.0\ntargets: {{supported: [{hosts}]}}\nplugins_dir: plugins\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\n{lint}"
            ),
        );
    }

    fn root(&self) -> &Path {
        &self.scratch
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        write(&self.root().join(path), content);
    }

    /// A hooks plugin: manifest, `hooks/hooks.json` and the named `scripts/` files.
    fn plugin(&self, name: &str, hooks: &str, scripts: &[&str]) {
        self.write(&format!("plugins/{name}/plugin.yaml"), PLUGIN_INFO);
        self.write(&format!("plugins/{name}/hooks/hooks.json"), hooks);
        for script in scripts {
            self.write(&format!("plugins/{name}/scripts/{script}"), SCRIPT);
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        weaft()
            .current_dir(self.root())
            .args(args)
            .args(["--manifest-path", "weaft.yaml"])
            .output()
            .unwrap()
    }

    fn read(&self, path: &str) -> Vec<u8> {
        fs::read(self.root().join(path)).unwrap_or_else(|error| panic!("read {path}: {error}"))
    }

    fn exists(&self, path: &str) -> bool {
        self.root().join(path).symlink_metadata().is_ok()
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).replace('\\', "/")
}

/// Raw stdout: preview bodies hold JSON escapes, so backslashes stay as written.
fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn log(out: &Output) -> String {
    format!(
        "status {:?}\n--- stdout\n{}\n--- stderr\n{}",
        out.status.code(),
        stdout(out),
        stderr(out)
    )
}

fn succeeded(out: &Output, what: &str) {
    assert!(out.status.success(), "{what} failed\n{}", log(out));
}

fn failed(out: &Output, what: &str) {
    assert_eq!(
        out.status.code(),
        Some(1),
        "{what} did not exit with code 1\n{}",
        log(out)
    );
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// What an admitted route does to one handler, as the stable WLH005 outcome segment names it.
enum Outcome {
    Replaced(&'static str, Option<&'static str>),
    Withdrawn,
}

/// One expected route notice: host, authored event/matcher, handler pointer and outcome.
struct Notice {
    host: &'static str,
    event: &'static str,
    matcher: Option<&'static str>,
    pointer: &'static str,
    outcome: Outcome,
}

impl Notice {
    /// The stable WLH005 line prefix (docs/src/rules/wlh005.md):
    /// `[<plugin>] <host>: hook `E`[ matcher `m`] at <ptr> <outcome>`.
    fn prefix(&self, plugin: &str) -> String {
        let matcher = self
            .matcher
            .map_or_else(String::new, |m| format!(" matcher `{m}`"));
        let outcome = match self.outcome {
            Outcome::Withdrawn => "withdrawn (drop)".to_owned(),
            Outcome::Replaced(event, None) => format!("replaced on `{event}`"),
            Outcome::Replaced(event, Some(m)) => {
                format!("replaced on `{event}` with matcher `{m}`")
            },
        };
        format!(
            "{NOTICE}[{plugin}] {}: hook `{}`{matcher} at {} {outcome}",
            self.host, self.event, self.pointer
        )
    }

    fn matches(&self, plugin: &str, line: &str) -> bool {
        let Some(rest) = line.strip_prefix(&self.prefix(plugin)) else {
            return false;
        };
        let withdrawn = matches!(self.outcome, Outcome::Withdrawn);
        // Drop wording only on drops, no undeclared destination matcher, and the source location.
        line.contains("withdrawn (drop)") == withdrawn
            && !rest.starts_with(" with matcher")
            && line.contains(&format!("plugins/{plugin}/hooks/hooks.json"))
    }
}

/// Every rendered route notice, whatever its prefix, but not a WLF001 config error naming it.
fn notice_lines(log: &str) -> Vec<&str> {
    log.lines()
        .filter(|line| line.contains("WLH005 hook-route") && !line.starts_with("error[WLF001 "))
        .collect()
}

/// Exactly one line per expected notice (restricted to `hosts`) and no other route notice.
fn assert_notices(log: &str, expected: &[Notice], hosts: &[&str], what: &str) {
    assert_plugin_notices(log, "memo", expected, hosts, what);
}

fn assert_plugin_notices(log: &str, plugin: &str, expected: &[Notice], hosts: &[&str], what: &str) {
    let expected: Vec<_> = expected
        .iter()
        .filter(|notice| hosts.contains(&notice.host))
        .collect();
    let lines = notice_lines(log);
    assert_eq!(
        lines.len(),
        expected.len(),
        "{what}: route notice count\n{log}"
    );
    for notice in expected {
        let matching = lines
            .iter()
            .filter(|line| notice.matches(plugin, line))
            .count();
        assert_eq!(
            matching,
            1,
            "{what}: one notice starting `{}`\n{log}",
            notice.prefix(plugin)
        );
    }
}

/// The text of one preview section, without the trailing blank lines `preview` adds.
fn preview_body<'a>(stdout: &'a str, path: &str) -> Option<&'a str> {
    let header = format!("# === {path} ===\n");
    let rest = &stdout[stdout.find(&header)? + header.len()..];
    let end = rest.find("\n# === ").unwrap_or(rest.len());
    Some(rest[..end].trim_end_matches('\n'))
}

fn zip_member(archive: &Inventory, path: &str) -> Option<String> {
    archive
        .get(path)
        .cloned()
        .flatten()
        .map(|bytes| text(&bytes))
}

/// Clean source: both hosts translate by identity (Codex maps `Write` to `apply_patch`).
const CLEAN: &str = r#"{"hooks":{"PostToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh","timeout":30}]}],"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/handoff-stop.sh","timeout":10}]}]}}"#;

/// Claude Code admits no move pair, so its move fails; its admitted drop draws no notice, while
/// Codex (later in registry order) drops `handoff-stop.sh` and keeps `stop-log.sh`.
const CLAUDE_FAILS: &str = r#"{"hooks":{"PostToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh","timeout":30,"targets":{"claude-code":{"event":"Stop"}}}]}],"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/handoff-stop.sh","timeout":10,"targets":{"codex":{"drop":true}}},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":10,"targets":{"claude-code":{"drop":true}}}]}]}}"#;

const FAILING_SCRIPTS: &[&str] = &["frontmatter-normalize.sh", "handoff-stop.sh", "stop-log.sh"];

fn failure_lines<'a>(log: &'a str, host: &str) -> Vec<&'a str> {
    log.lines()
        .filter(|line| line.starts_with(FAILURE) && line.contains(host))
        .collect()
}

fn assert_claude_failure(log: &str) {
    let lines = failure_lines(log, "claude-code");
    assert_eq!(lines.len(), 1, "{log}");
    for fact in ["[memo]", MEMO_HOOKS, "/hooks/PostToolUse/0/hooks/0"] {
        assert!(lines[0].contains(fact), "WLH006 names {fact}\n{log}");
    }
    assert!(
        notice_lines(log)
            .iter()
            .all(|line| line.starts_with(NOTICE) && !line.contains("claude-code")),
        "a failed host gets no route notice\n{log}"
    );
}

fn assert_codex_published(project: &Collection, out: &str) {
    let codex = text(&project.read(&format!("{out}/codex/{MEMO_HOOKS}")));
    assert!(
        codex.contains("stop-log.sh") && !codex.contains("handoff-stop.sh"),
        "{codex}"
    );
    assert!(codex.contains("\"apply_patch\""), "{codex}");
}

/// A directory tree with link targets recorded, so links are compared rather than followed.
#[derive(Debug, PartialEq, Eq)]
enum Node {
    Dir,
    File(Vec<u8>),
    Link(PathBuf),
}

fn snapshot(root: &Path) -> BTreeMap<String, Node> {
    fn walk(dir: &Path, prefix: &str, nodes: &mut BTreeMap<String, Node>) {
        let entries =
            fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display()));
        for entry in entries {
            let entry = entry.unwrap();
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type().unwrap();
            if kind.is_symlink() {
                nodes.insert(name, Node::Link(fs::read_link(entry.path()).unwrap()));
            } else if kind.is_dir() {
                nodes.insert(format!("{name}/"), Node::Dir);
                walk(&entry.path(), &format!("{name}/"), nodes);
            } else {
                nodes.insert(name, Node::File(fs::read(entry.path()).unwrap()));
            }
        }
    }
    assert!(root.is_dir(), "snapshot root {} must exist", root.display());
    let mut nodes = BTreeMap::new();
    walk(root, "", &mut nodes);
    nodes
}

/// Well-formed sources Codex rejects: (case, source, pointer the WLH006 must name).
const CODEX_REJECTIONS: [(&str, &str, &str); 4] = [
    (
        "no identity event",
        r#"{"hooks":{"Notification":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/notify.sh","timeout":10}]}]}}"#,
        "/hooks/Notification",
    ),
    (
        "unsupported handler type",
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"http","url":"https://hooks.example.com/audit","timeout":10}]}]}}"#,
        "/hooks/PreToolUse/0/hooks/0",
    ),
    (
        "ineligible plain move",
        r#"{"hooks":{"PostToolUse":[{"matcher":"AskUserQuestion","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/notify.sh","timeout":10,"targets":{"codex":{"event":"UserPromptSubmit"}}}]}]}}"#,
        "/hooks/PostToolUse/0/hooks/0",
    ),
    (
        "unverified execution control",
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/notify.sh","timeout":10,"once":true}]}]}}"#,
        "/hooks/SessionStart/0/hooks/0/once",
    ),
];

fn unread_lines<'a>(log: &'a str, rule: &str, pointer: &str) -> Vec<&'a str> {
    let marker = format!("[{rule} ");
    log.lines()
        .filter(|line| line.contains(&marker) && line.contains(pointer))
        .collect()
}

const MEMO: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/memory-inject.sh","timeout":20}]}]}}"#;

const MEMO_EMITTED: &str = "{\n  \"hooks\": {\n    \"SessionStart\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"\\\"${CLAUDE_PLUGIN_ROOT}\\\"/scripts/memory-inject.sh\",\n            \"timeout\": 20\n          }\n        ]\n      }\n    ]\n  }\n}\n";

/// `MEMO` and `MEMO_EMITTED` with the hook timeout raised from 20 to 25 seconds.
fn retimed(hooks: &str) -> String {
    let (source, emitted) = (r#""timeout":20"#, r#""timeout": 20"#);
    assert!(hooks.contains(source) ^ hooks.contains(emitted), "{hooks}");
    hooks
        .replace(source, r#""timeout":25"#)
        .replace(emitted, r#""timeout": 25"#)
}

const HANDOFF: &str = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/handoff-stop.sh","timeout":10}]}]}}"#;

const QUIET: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/quiet.sh","timeout":20,"targets":{"claude-code":{"drop":true},"codex":{"drop":true}}}]}]}}"#;

/// Two hooks-only plugins and one whose every handler drops on both hosts.
fn packages() -> Collection {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    project.plugin("quiet", QUIET, &["quiet.sh"]);
    project.plugin("empty", EMPTY, &[]);
    project
}

const EMPTY: &str = r#"{"hooks":{}}"#;

const EMPTY_RESULT: &str = "warning[WLH007 hook-empty]: ";

/// Exactly one empty-result advisory per (plugin, host), naming hooks.json, and no other.
fn assert_empty_results(log: &str, plugins: &[&str], hosts: &[&str], what: &str) {
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with(EMPTY_RESULT))
        .collect();
    assert_eq!(
        lines.len(),
        plugins.len() * hosts.len(),
        "{what}: WLH007 count\n{log}"
    );
    for plugin in plugins {
        for host in hosts {
            let matching = lines
                .iter()
                .filter(|line| {
                    line.starts_with(&format!("{EMPTY_RESULT}[{plugin}] "))
                        && line.contains(host)
                        && line.contains(&format!("plugins/{plugin}/hooks/hooks.json"))
                })
                .count();
            assert_eq!(matching, 1, "{what}: WLH007 for {plugin} on {host}\n{log}");
        }
    }
}

fn manifest_path(host: &str, plugin: &str) -> String {
    let dir = if host == "codex" {
        ".codex-plugin"
    } else {
        ".claude-plugin"
    };
    format!("out/{host}/plugins/{plugin}/{dir}/plugin.json")
}

/// Unix mode of each ZIP member from the central directory (checks as in `zip_tests.rs`).
fn zip_modes(bytes: &[u8]) -> BTreeMap<String, u32> {
    let u16_at = |i: usize| usize::from(u16::from_le_bytes(bytes[i..i + 2].try_into().unwrap()));
    let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let end = bytes.len() - 22;
    let mut header = u32_at(end + 16) as usize;
    let mut modes = BTreeMap::new();
    for _ in 0..u16_at(end + 10) {
        assert_eq!(&bytes[header..header + 4], b"PK\x01\x02");
        assert_eq!(bytes[header + 5], 3, "Unix creator");
        let name_len = u16_at(header + 28);
        let name = std::str::from_utf8(&bytes[header + 46..header + 46 + name_len]).unwrap();
        assert!(
            modes
                .insert(name.to_owned(), u32_at(header + 38) >> 16)
                .is_none(),
            "duplicate member {name}"
        );
        header += 46 + name_len + u16_at(header + 30) + u16_at(header + 32);
    }
    assert_eq!(header, end);
    modes
}

const ROUTED_MEMO: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/memory-inject.sh","timeout":25,"targets":{"claude-code":{"drop":true}}}]}]}}"#;

const UNSAFE: &str = "error[WLH008 hook-output-unsafe]: ";

const CLAUDE_SIDECAR: &str = "out/.weaft/claude-code.sourcemap.json";

/// Whole-word match, so `unlinked` does not count as `linked`.
fn has_word(line: &str, word: &str) -> bool {
    line.split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .any(|token| token == word)
}

/// The withheld host's one containment error names it and the destination relative to `--out`;
/// the clean host gets none, and nothing is reported as a translation failure.
fn assert_containment_error(built: &Output, host: &str, destination: &str, stale: bool) {
    let log = stderr(built);
    assert_eq!(built.status.code(), Some(1), "{}", self::log(built));
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with(UNSAFE))
        .collect();
    assert_eq!(lines.len(), 1, "one WLH008 for the withheld host\n{log}");
    let line = lines[0];
    assert!(
        line.contains(host) && line.contains(destination),
        "WLH008 names {destination}\n{log}"
    );
    let wording: &[&str] = if stale {
        &["stale"]
    } else {
        &["linked", "non-regular", "outside"]
    };
    assert!(
        wording.iter().any(|word| has_word(line, word)),
        "WLH008 says one of {wording:?}\n{log}"
    );
    assert!(!log.contains("[WLH006 "), "{log}");
}

fn add_skill(project: &Collection, plugin: &str) {
    project.write(
        &format!("plugins/{plugin}/skills/recall.md"),
        "---\nname: recall\ndescription: Recalls notes.\n---\nRecall notes.\n",
    );
}
