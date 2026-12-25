//! Extended rule behavior through discovery and the public JSON v1 output.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod authoring_and_emitted_hooks;
mod markdown_paths_and_agent_fields;
mod path_elisions_dispatch_hooks;

use crate::support::Project;

use serde_json::{Value, json};

const SETTINGS: &str = ".claude/settings.json";

fn repo() -> Project {
    let tree = Project::new();
    tree.git_dir(".");
    tree
}

fn lint(tree: &Project, args: &[&str], code: i32) -> Value {
    let result = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .code(code);
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

fn findings<'a>(scan: &'a Value, rule: &str) -> Vec<&'a Value> {
    scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["rule"] == rule)
        .collect()
}

fn check_cases(scan: &Value, cases: &[(&str, &str, &str)]) {
    let mut problems = Vec::new();
    for (rule, bad, good) in cases {
        let matches = findings(scan, rule);
        if !matches
            .iter()
            .any(|item| item["path"] == *bad && item["severity"] == "warning")
        {
            problems.push(format!("missing {rule} warning at {bad}"));
        }
        if matches.iter().any(|item| item["path"] == *good) {
            problems.push(format!("unexpected {rule} at {good}"));
        }
    }
    assert!(problems.is_empty(), "{}\n{scan}", problems.join("\n"));
}

fn prompt(tree: &Project, path: &str, name: &str, fields: &str, body: &str) {
    tree.file(
        path,
        format!("---\nname: {name}\ndescription: Reviews files.\n{fields}---\n{body}\n"),
    );
}

fn plugin(tree: &Project, dir: &str, contents: &Value) {
    tree.file(
        &format!("plugins/{dir}/.claude-plugin/plugin.json"),
        contents.to_string(),
    );
}

fn assert_native_and_emitted_references(body: &str, expected: &[&str]) {
    let path = "plugins/inspect/skills/check/SKILL.md";
    for (prefix, args) in [
        ("", &[][..]),
        ("out/", &["--emitted", "claude-code", "out"][..]),
    ] {
        let tree = repo();
        tree.file(
            &format!("{prefix}plugins/inspect/.claude-plugin/plugin.json"),
            r#"{"name":"inspect"}"#,
        );
        tree.file(
            &format!("{prefix}plugins/inspect/shared/worker.md"),
            "# Worker\n",
        );
        tree.file(
            &format!("{prefix}plugins/inspect/shared/notes(v2).md"),
            "# Notes\n",
        );
        tree.file(
            &format!("{prefix}plugins/inspect/working file.md"),
            "Present.",
        );
        tree.file(
            &format!("{prefix}plugins/inspect/v1.2/present.txt"),
            "Present.",
        );
        prompt(&tree, &format!("{prefix}{path}"), "check", "", body);

        let scan = lint(&tree, args, 0);
        assert!(
            scan["files_checked"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["path"] == path),
            "fixture was not checked for {args:?}\n{scan}"
        );
        let actual = findings(&scan, "WLX006");
        for &message in expected {
            assert!(
                actual.iter().any(|item| {
                    item["message"] == message
                        && item["path"] == path
                        && item["severity"] == "warning"
                        && item["host"] == "claude-code"
                }),
                "missing diagnostic {message} for {args:?}\n{scan}"
            );
        }
        assert_eq!(
            actual.len(),
            expected.len(),
            "unexpected diagnostics for {args:?}\n{scan}"
        );
    }
}

fn hooks(tree: &Project, groups: &Value) {
    tree.file(
        SETTINGS,
        json!({"hooks": {"PreToolUse": groups}}).to_string(),
    );
}
