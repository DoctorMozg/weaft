//! Standalone hook checks over Claude and Codex plugin packages (ADR-0027 determination 10).

#![cfg(unix)]
#![allow(clippy::unwrap_used)]

#[expect(dead_code, reason = "this suite uses the CLI fixture helpers only")]
mod common;

use common::Tree;
use serde_json::{Value, json};

const OK: &str = "#!/bin/sh\nexit 0\n";

fn repo() -> Tree {
    let tree = Tree::new();
    tree.git_dir(".");
    tree
}

fn script(tree: &Tree, path: &str, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    tree.file(path, OK);
    std::fs::set_permissions(
        tree.path().join(path),
        std::fs::Permissions::from_mode(mode),
    )
    .unwrap();
}

fn hooks(commands: &[&str]) -> String {
    let handlers: Vec<_> = commands
        .iter()
        .map(|command| json!({"type": "command", "command": command}))
        .collect();
    json!({"hooks": {"SessionStart": [{"hooks": handlers}]}}).to_string()
}

fn lint(tree: &Tree, args: &[&str]) -> Value {
    let run = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .success();
    serde_json::from_slice(&run.get_output().stdout).unwrap()
}

fn findings<'a>(scan: &'a Value, rule: &str, host: &str, path: &str) -> Vec<&'a str> {
    scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["rule"] == rule && item["host"] == host && item["path"] == path)
        .map(|item| item["message"].as_str().unwrap())
        .collect()
}

fn count(messages: &[&str], needle: &str) -> usize {
    messages
        .iter()
        .filter(|message| message.contains(needle))
        .count()
}

/// A package with executable, 0644 and missing scripts behind the host's root spellings.
fn package(tree: &Tree, base: &str, manifest: (&str, &str), commands: &[&str]) -> String {
    tree.file(&format!("{base}/{}", manifest.0), manifest.1);
    script(tree, &format!("{base}/scripts/ok.sh"), 0o755);
    script(tree, &format!("{base}/scripts/noexec.sh"), 0o644);
    script(tree, &format!("{base}/scripts/alias-noexec.sh"), 0o644);
    script(tree, &format!("{base}/scripts/relative-noexec.sh"), 0o644);
    let path = format!("{base}/hooks/hooks.json");
    tree.file(&path, hooks(commands));
    path
}

const CLAUDE_COMMANDS: &[&str] = &[
    r#""${CLAUDE_PLUGIN_ROOT}"/scripts/ok.sh"#,
    r#""${CLAUDE_PLUGIN_ROOT}"/scripts/noexec.sh"#,
    r#""${CLAUDE_PLUGIN_ROOT}"/scripts/missing.sh"#,
    "bash ${CLAUDE_PLUGIN_ROOT}/scripts/ok.sh",
];

const CODEX_COMMANDS: &[&str] = &[
    r#""${CLAUDE_PLUGIN_ROOT}"/scripts/ok.sh"#,
    r#""${PLUGIN_ROOT}"/scripts/ok.sh"#,
    r#""${PLUGIN_ROOT}"/scripts/alias-noexec.sh"#,
    r#""${CLAUDE_PLUGIN_ROOT}"/scripts/missing.sh"#,
    "bash ${CLAUDE_PLUGIN_ROOT}/scripts/ok.sh",
    // Unqualified relative path: Codex has no verified plugin root for it (determination 10).
    "scripts/relative-noexec.sh",
];

fn assert_claude(scan: &Value, path: &str) {
    let missing = findings(scan, "WLH002", "claude-code", path);
    assert_eq!(missing.len(), 2, "{scan}");
    assert_eq!(count(&missing, "noexec.sh"), 1, "{scan}");
    assert_eq!(count(&missing, "missing.sh"), 1, "{scan}");
    assert_eq!(count(&missing, "ok.sh"), 0, "{scan}");
    assert_eq!(
        findings(scan, "WLH003", "claude-code", path).len(),
        1,
        "{scan}"
    );
}

fn assert_codex(scan: &Value, path: &str) {
    let missing = findings(scan, "WLH002", "codex", path);
    assert_eq!(missing.len(), 2, "{scan}");
    // `${PLUGIN_ROOT}` is a documented Codex root alias, so its 0644 script is resolved.
    assert_eq!(count(&missing, "scripts/alias-noexec.sh"), 1, "{scan}");
    // The unqualified relative script is never resolved against a guessed root.
    assert_eq!(count(&missing, "relative-noexec.sh"), 0, "{scan}");
    let all: Vec<&str> = scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["host"] == "codex" && item["path"] == path)
        .map(|item| item["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        count(&all, "relative-noexec.sh"),
        0,
        "no resolved-script claim\n{scan}"
    );
    assert_eq!(count(&missing, "missing.sh"), 1, "{scan}");
    assert_eq!(count(&missing, "ok.sh"), 0, "{scan}");
    assert_eq!(findings(scan, "WLH003", "codex", path).len(), 1, "{scan}");
}

#[test]
fn native_claude_package_hooks_check_plugin_root_scripts() {
    let tree = repo();
    let path = package(
        &tree,
        "plugins/memo",
        (".claude-plugin/plugin.json", r#"{"name":"memo"}"#),
        CLAUDE_COMMANDS,
    );
    assert_claude(&lint(&tree, &[]), &path);
}

#[test]
fn native_codex_package_hooks_resolve_root_aliases_and_manifest_pointer() {
    let tree = repo();
    let path = package(
        &tree,
        "plugins/memo",
        (
            ".codex-plugin/plugin.json",
            r#"{"name":"memo","hooks":"./hooks/hooks.json"}"#,
        ),
        CODEX_COMMANDS,
    );
    assert_codex(&lint(&tree, &[]), &path);
}

#[test]
fn emitted_packages_use_filesystem_modes_on_both_hosts() {
    let tree = repo();
    let claude = package(
        &tree,
        "out/claude-code/plugins/memo",
        (".claude-plugin/plugin.json", r#"{"name":"memo"}"#),
        CLAUDE_COMMANDS,
    );
    let codex = package(
        &tree,
        "out/codex/plugins/memo",
        (
            ".codex-plugin/plugin.json",
            r#"{"name":"memo","hooks":"./hooks/hooks.json"}"#,
        ),
        CODEX_COMMANDS,
    );
    let rel = |path: &str, host: &str| {
        path.strip_prefix(&format!("out/{host}/"))
            .unwrap()
            .to_owned()
    };
    assert_claude(
        &lint(&tree, &["--emitted", "claude-code", "out/claude-code"]),
        &rel(&claude, "claude-code"),
    );
    assert_codex(
        &lint(&tree, &["--emitted", "codex", "out/codex"]),
        &rel(&codex, "codex"),
    );
}

#[test]
fn computed_codex_hook_path_is_reported_under_the_authoring_profile() {
    let tree = repo();
    let path = package(
        &tree,
        "plugins/memo",
        (
            ".codex-plugin/plugin.json",
            r#"{"name":"memo","hooks":"./hooks/hooks.json"}"#,
        ),
        &[
            r#"bash "$(dirname "$0")/scripts/ok.sh""#,
            r#""${CLAUDE_PLUGIN_ROOT}"/scripts/noexec.sh"#,
        ],
    );
    // The 0644 script finding proves the default scan read this file before WLH003 is judged.
    let scan = lint(&tree, &[]);
    assert_eq!(findings(&scan, "WLH002", "codex", &path).len(), 1, "{scan}");
    assert!(
        findings(&scan, "WLH003", "codex", &path).is_empty(),
        "{scan}"
    );
    let scan = lint(&tree, &["--profile", "authoring"]);
    assert_eq!(findings(&scan, "WLH003", "codex", &path).len(), 1, "{scan}");
}

#[test]
fn native_claude_package_hooks_report_an_unrecognized_event() {
    let tree = repo();
    let path = package(
        &tree,
        "plugins/memo",
        (".claude-plugin/plugin.json", r#"{"name":"memo"}"#),
        &[],
    );
    tree.file(
        &path,
        json!({"hooks": {"SessionBegin": [{"hooks": [
            {"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/ok.sh"}
        ]}]}})
        .to_string(),
    );
    let scan = lint(&tree, &[]);
    assert_eq!(
        findings(&scan, "WLH001", "claude-code", &path).len(),
        1,
        "{scan}"
    );
}
