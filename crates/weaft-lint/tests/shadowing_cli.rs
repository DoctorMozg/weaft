//! Shadowing checks through the standalone linter.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;

use common::Tree;
use serde_json::Value;

const REVIEWER: &str =
    "---\ndescription: Reviews changes\n'name': reviewer\n---\nReview each change.\n";

/// Select one host explicitly so inference cannot influence the result.
fn select_host(tree: &Tree, host: &str) {
    tree.file(
        "weaft-lint.toml",
        format!("version = 1\nhosts = [\"{host}\"]\n"),
    );
}

/// Collect both the findings and the inventory used to produce them.
fn lint(tree: &Tree, args: &[&str]) -> Value {
    let result = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .success();
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

/// Ignore unrelated lint families when checking shadowing.
fn findings<'a>(scan: &'a Value, rule: &str) -> Vec<&'a Value> {
    scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["rule"] == rule)
        .collect()
}

/// Ensure the negative tests include the candidates in the linter inventory.
fn assert_checked(scan: &Value, paths: &[&str]) {
    let checked: Vec<_> = scan["files_checked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(checked, paths);
}

#[test]
fn cursor_shadows_claude_agent_with_the_same_declared_name() {
    let tree = Tree::new();
    tree.git_dir(".");
    select_host(&tree, "cursor");
    let winner = ".cursor/agents/primary.md";
    let shadowed = ".claude/agents/secondary.md";
    tree.file(winner, REVIEWER);
    tree.file(shadowed, REVIEWER);

    let scan = lint(&tree, &[]);
    let hits = findings(&scan, "WLX003");
    let [finding] = hits.as_slice() else {
        panic!("expected one WLX003 finding, got {scan}");
    };
    assert_eq!(finding["path"], shadowed);
    assert_eq!(finding["host"], "cursor");
    assert_eq!(finding["line"], 3);
    assert!(finding.get("column").is_none());
    assert!(finding["message"].as_str().unwrap().contains(winner));
}

#[test]
fn cursor_uses_the_file_stem_when_the_name_is_omitted() {
    let tree = Tree::new();
    tree.git_dir(".");
    select_host(&tree, "cursor");
    let shadowed = ".claude/agents/reviewer.md";
    tree.file(".cursor/agents/primary.md", REVIEWER);
    tree.file(shadowed, "Review each change.\n");

    let scan = lint(&tree, &[]);
    let hits = findings(&scan, "WLX003");
    let [finding] = hits.as_slice() else {
        panic!("expected one WLX003 finding, got {scan}");
    };
    assert_eq!(finding["path"], shadowed);
    assert!(finding.get("line").is_none());
}

#[test]
fn unusable_declared_names_do_not_collide_or_fall_back_to_the_stem() {
    let tree = Tree::new();
    tree.git_dir(".");
    select_host(&tree, "cursor");
    let claude = ".claude/agents/reviewer.md";
    let cursor = ".cursor/agents/reviewer.md";

    for value in ["\"\"", "\"   \"", "null", "123"] {
        let contents = format!("---\nname: {value}\ndescription: Reviews changes\n---\n");
        tree.file(claude, &contents);
        tree.file(cursor, &contents);

        let scan = lint(&tree, &[]);
        assert_checked(&scan, &[claude, cursor]);
        assert!(findings(&scan, "WLX003").is_empty(), "{value}: {scan}");
    }
}

#[test]
fn non_mapping_agent_frontmatter_does_not_fall_back_to_the_stem() {
    let tree = Tree::new();
    tree.git_dir(".");
    select_host(&tree, "cursor");
    let claude = ".claude/agents/reviewer.md";
    let cursor = ".cursor/agents/primary.md";
    tree.file(claude, "---\n- reviewer\n---\nReview each change.\n");
    tree.file(cursor, REVIEWER);

    let scan = lint(&tree, &[]);
    assert_checked(&scan, &[claude, cursor]);
    assert!(findings(&scan, "WLX003").is_empty(), "{scan}");
}

#[test]
fn malformed_agent_frontmatter_does_not_fall_back_to_the_file_stem() {
    let tree = Tree::new();
    tree.git_dir(".");
    select_host(&tree, "cursor");
    let malformed = ".claude/agents/reviewer.md";
    tree.file(".cursor/agents/primary.md", REVIEWER);
    tree.file(malformed, "---\nname: @invalid\n---\nReview each change.\n");

    let scan = lint(&tree, &[]);
    let parse_errors = findings(&scan, "WLS004");
    assert_eq!(parse_errors.len(), 1);
    assert_eq!(parse_errors[0]["path"], malformed);
    assert!(findings(&scan, "WLX003").is_empty());
}

#[test]
fn opencode_prefers_agents_md_over_claude_md_in_the_same_directory() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "# Primary instructions\n");
    tree.file("CLAUDE.md", "# Fallback instructions\n");
    select_host(&tree, "opencode");

    let scan = lint(&tree, &[]);
    let hits = findings(&scan, "WLX004");
    let [finding] = hits.as_slice() else {
        panic!("expected one WLX004 finding, got {scan}");
    };
    assert_eq!(finding["path"], "CLAUDE.md");
    assert_eq!(finding["host"], "opencode");
    assert!(finding["message"].as_str().unwrap().contains("AGENTS.md"));

    select_host(&tree, "claude-code");
    let scan = lint(&tree, &[]);
    assert_checked(&scan, &["AGENTS.md", "CLAUDE.md"]);
    assert!(findings(&scan, "WLX004").is_empty());
}

#[test]
fn opencode_reports_a_shadowed_fallback_in_a_nested_directory() {
    let tree = Tree::new();
    tree.git_dir(".");
    select_host(&tree, "opencode");
    let winner = "nested/AGENTS.md";
    let shadowed = "nested/CLAUDE.md";
    tree.file(winner, "# Primary instructions\n");
    tree.file(shadowed, "# Fallback instructions\n");

    let scan = lint(&tree, &[]);
    assert_checked(&scan, &[winner, shadowed]);
    let hits = findings(&scan, "WLX004");
    let [finding] = hits.as_slice() else {
        panic!("expected one WLX004 finding, got {scan}");
    };
    assert_eq!(finding["path"], shadowed);
    assert_eq!(finding["host"], "opencode");
    assert!(finding["message"].as_str().unwrap().contains(winner));
}

#[test]
fn opencode_does_not_compare_instructions_in_different_directories() {
    let tree = Tree::new();
    tree.git_dir(".");
    select_host(&tree, "opencode");
    tree.file("nested/AGENTS.md", "# Nested instructions\n");
    tree.file("CLAUDE.md", "# Root instructions\n");

    let scan = lint(&tree, &[]);
    assert_checked(&scan, &["CLAUDE.md", "nested/AGENTS.md"]);
    assert!(findings(&scan, "WLX004").is_empty());
}

#[test]
fn cursor_does_not_compare_agents_across_sibling_repositories() {
    let tree = Tree::new();
    select_host(&tree, "cursor");
    tree.git_dir("one");
    tree.git_file("two");
    let left = "one/.claude/agents/x.md";
    let right_claude = "two/.claude/agents/x.md";
    let right_cursor = "two/.cursor/agents/x.md";
    tree.file(left, REVIEWER);
    tree.file(right_claude, REVIEWER);

    let args = ["--root", ".", "one", "two"];
    let scan = lint(&tree, &args);
    assert_checked(&scan, &[left, right_claude]);
    assert!(findings(&scan, "WLX003").is_empty());

    std::fs::remove_file(tree.path().join(right_claude)).unwrap();
    tree.file(right_cursor, REVIEWER);
    let scan = lint(&tree, &args);
    assert_checked(&scan, &[left, right_cursor]);
    assert!(findings(&scan, "WLX003").is_empty());
}

#[test]
fn cursor_warns_about_cross_layout_names_within_one_checkout() {
    let tree = Tree::new();
    tree.git_dir(".");
    select_host(&tree, "cursor");
    let shadowed = ".claude/agents/reviewer.md";
    let candidate = "nested/.cursor/agents/reviewer.md";
    tree.file(shadowed, REVIEWER);
    tree.file(candidate, REVIEWER);

    let scan = lint(&tree, &[]);
    assert_checked(&scan, &[shadowed, candidate]);
    let hits = findings(&scan, "WLX003");
    let [finding] = hits.as_slice() else {
        panic!("expected one WLX003 finding, got {scan}");
    };
    assert_eq!(finding["severity"], "warning");
    assert_eq!(finding["path"], shadowed);
    assert!(finding["message"].as_str().unwrap().contains(candidate));
}

#[test]
fn claude_code_does_not_report_duplicates_within_one_agent_directory() {
    let tree = Tree::new();
    tree.git_dir(".");
    select_host(&tree, "claude-code");
    let paths = [".claude/agents/one.md", ".claude/agents/two.md"];
    for file in paths {
        tree.file(file, REVIEWER);
    }

    let scan = lint(&tree, &[]);
    assert_checked(&scan, &paths);
    assert!(findings(&scan, "WLX003").is_empty());
}
