//! Quoting checks for hook-root variables in POSIX shell commands.

#![allow(clippy::unwrap_used)]

#[expect(dead_code, reason = "this suite uses the CLI fixture helpers only")]
mod common;

use common::Tree;
use serde_json::{Value, json};
use weaft_lint::{CompiledFile, CompilerInput};

const SETTINGS: &str = ".claude/settings.json";
const POSITIVE: [&str; 3] = [
    "echo ${CLAUDE_PLUGIN_ROOT}",
    "echo $CLAUDE_PLUGIN_ROOT",
    "echo ${CLAUDE_PLUGIN_ROOT}/scripts",
];
const CLEAN: [&str; 7] = [
    r#"echo "${CLAUDE_PLUGIN_ROOT}""#,
    r"echo '${CLAUDE_PLUGIN_ROOT}'",
    r"echo \${CLAUDE_PLUGIN_ROOT}",
    "echo ${CLAUDE_PLUGIN_ROOT_X}",
    "echo $CLAUDE_PLUGIN_ROOTS",
    "echo $CLAUDE_PLUGIN_ROOT_X/scripts",
    "echo ${UNRELATED}",
];

fn settings(commands: &[&str]) -> String {
    let commands: Vec<_> = commands
        .iter()
        .map(|command| json!({"type": "command", "command": command, "shell": "bash"}))
        .collect();
    json!({"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": commands}]}}).to_string()
}

#[test]
fn native_lint_checks_exact_unquoted_hook_roots() {
    let tree = Tree::new();
    tree.git_dir(".");
    for (commands, expected) in [(&POSITIVE[..], POSITIVE.len()), (&CLEAN[..], 0)] {
        tree.file(SETTINGS, settings(commands));
        let run = tree.cmd().args(["--format", "json"]).assert().success();
        let report: Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
        let count = report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|finding| finding["rule"] == "WLH003")
            .count();
        assert_eq!(count, expected, "{report}");
    }
}

#[test]
fn embedded_lint_checks_exact_unquoted_hook_roots() {
    for (commands, expected) in [(&POSITIVE[..], POSITIVE.len()), (&CLEAN[..], 0)] {
        let findings = weaft_lint::lint_compiled(CompilerInput {
            host: "claude-code",
            profiles: &[],
            files: vec![CompiledFile {
                path: SETTINGS.to_owned(),
                contents: Some(settings(commands)),
            }],
            assets: Default::default(),
            marketplace: None,
            plugins: Default::default(),
        });
        let warnings: Vec<_> = findings
            .iter()
            .filter(|finding| finding.rule() == &weaft_hosts::rules::WLH003)
            .map(|finding| finding.message.as_str())
            .collect();
        assert_eq!(warnings.len(), expected, "{warnings:#?}");
    }
}
