//! Frozen v1 `weaft-lint.toml` compatibility baseline tests (ADR-0011 D15, ADR-0014 §4, ADR-0016).

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;

use common::Tree;
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Recursively copy the committed baseline fixture into an isolated git checkout.
fn copy_dir_into_tree(src: &Path, tree: &Tree, rel_prefix: &str) {
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let file_name = entry.file_name();
        let name = file_name.to_str().unwrap();
        let rel = if rel_prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{rel_prefix}/{name}")
        };
        let path = entry.path();
        if path.is_dir() {
            copy_dir_into_tree(&path, tree, &rel);
        } else {
            tree.file(&rel, fs::read(&path).unwrap());
        }
    }
}

/// Create an isolated checkout containing the committed v1 config baseline fixture.
fn baseline_tree() -> Tree {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config-baseline");
    let tree = Tree::new();
    tree.git_dir(".");
    copy_dir_into_tree(&fixture, &tree, "");
    tree
}

fn run_json(tree: &Tree, expected_code: i32) -> Value {
    let output = tree
        .cmd()
        .args(["--format", "json"])
        .assert()
        .code(expected_code);
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

fn checked_paths(scan: &Value) -> Vec<&str> {
    scan["files_checked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["path"].as_str().unwrap())
        .collect()
}

#[test]
fn v1_config_baseline_fixture_passes_and_emits_v1_json() {
    let tree = baseline_tree();
    tree.file(
        ".cursor/rules/excluded.mdc",
        "This rule is excluded by the fixture.",
    );

    let scan = run_json(&tree, 0);

    assert_eq!(scan["version"], 1);
    assert!(
        scan["findings"].as_array().unwrap().is_empty(),
        "expected no findings or config notices, got {scan}"
    );
    let paths = checked_paths(&scan);
    assert!(
        paths.contains(&".agents/skills/clean-skill/SKILL.md"),
        "{paths:?}"
    );
    assert!(paths.contains(&".cursor/rules/baseline.mdc"), "{paths:?}");
    assert!(!paths.contains(&".cursor/rules/excluded.mdc"), "{paths:?}");
    assert!(paths.contains(&"TEAM.md"), "{paths:?}");
    assert!(paths.contains(&"legacy/CLAUDE.md"), "{paths:?}");
    assert!(
        !paths.iter().any(|path| path.starts_with("vendor/")),
        "vendor/ must be excluded: {paths:?}"
    );
}

#[test]
fn v1_config_baseline_exact_rule_overrides_category_off_and_uses_codex_settings() {
    let tree = baseline_tree();
    // Exceeds [codex].project_doc_max_bytes = 16384 while remaining below the 32 KiB default.
    tree.file("TEAM.md", "A".repeat(17_000));
    tree.file(".cursor/rules/over-budget.mdc", " a".repeat(7_000));

    let scan = run_json(&tree, 1);

    assert_eq!(scan["version"], 1);
    let findings = scan["findings"].as_array().unwrap();
    let [finding] = findings.as_slice() else {
        panic!("expected one WLB004 finding, got {scan}");
    };
    assert_eq!(finding["rule"], "WLB004");
    assert_eq!(finding["severity"], "error");
    assert_eq!(finding["path"], "TEAM.md");
    assert_eq!(finding["host"], "codex");
}

#[test]
fn v1_config_baseline_suppresses_exact_rules_under_the_ignored_prefix() {
    let tree = baseline_tree();
    for (prefix, name) in [("", "active"), ("legacy/", "legacy")] {
        let agent = format!("---\nname: {name}\ndescription: Reviews code\n---\nReview changes.\n");
        tree.file(&format!("{prefix}.cursor/agents/{name}.md"), &agent);
        tree.file(&format!("{prefix}.claude/agents/{name}.md"), &agent);
    }

    let scan = run_json(&tree, 0);

    let paths = checked_paths(&scan);
    assert!(
        paths.contains(&"legacy/.claude/agents/legacy.md"),
        "{paths:?}"
    );
    let findings = scan["findings"].as_array().unwrap();
    let [finding] = findings.as_slice() else {
        panic!("expected one WLX003 finding, got {scan}");
    };
    assert_eq!(finding["rule"], "WLX003");
    assert_eq!(finding["path"], ".claude/agents/active.md");
}

#[test]
fn v1_config_baseline_applies_global_level_to_portable_findings() {
    let tree = baseline_tree();
    tree.file(
        ".claude/skills/non-portable/SKILL.md",
        "---\nname: non-portable\ndescription: Uses a Claude-only key.\ndisable-model-invocation: true\n---\n# Body\n",
    );

    let scan = run_json(&tree, 0);

    assert_eq!(scan["version"], 1);
    let findings = scan["findings"].as_array().unwrap();
    assert!(
        findings.iter().any(|finding| {
            finding["rule"] == "WLA001"
                && finding["severity"] == "warning"
                && finding["path"] == ".claude/skills/non-portable/SKILL.md"
        }),
        "expected WLA001 downgraded by the global selector, got {scan}"
    );
}
