//! Lint the compiler's output layout through the standalone CLI.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[expect(dead_code, reason = "these tests use a subset of the shared fixture")]
mod common;

use common::Tree;
use predicates::prelude::*;
use serde_json::{Value, json};

const INVALID_SKILL: &str = "---\ndescription: @review\n---\nReview code.\n";
const AGENT: &str = "---\nname: review\ndescription: Review code\n---\nReview code.\n";

/// Inspect the v1 inventory and findings through the public command.
fn scan(tree: &Tree, host: &str, code: i32) -> Value {
    let output = tree
        .cmd()
        .args(["--format", "json", "--emitted", host, "out"])
        .assert()
        .code(code);
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

/// Check the exact skipped paths and require a reason for each.
fn skipped_paths(result: &Value) -> Vec<&str> {
    result["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            assert!(!file["reason"].as_str().unwrap().trim().is_empty());
            file["path"].as_str().unwrap()
        })
        .collect()
}

#[test]
fn claude_layout_checks_only_matrix_paths_and_reports_skips() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("out/CLAUDE.md", "Project instructions.\n");
    tree.file("out/agents/review.md", AGENT);
    tree.file("out/skills/review/SKILL.md", INVALID_SKILL);
    tree.file("out/skills/deep/review/SKILL.md", INVALID_SKILL);
    tree.file("out/skills/review/assets/sample.md", INVALID_SKILL);
    tree.file("out/agents/nested/review.md", AGENT);
    tree.file("out/prefix/skills/review/SKILL.md", INVALID_SKILL);
    tree.file("out/.claude/skills/review/SKILL.md", INVALID_SKILL);
    tree.file("out/.mcp.json", "{}");
    tree.file("out/.claude/settings.json", "{}");
    tree.file("out/plugins/review/skills/review/SKILL.md", INVALID_SKILL);

    let result = scan(&tree, "claude-code", 0);

    assert_eq!(
        result["files_checked"],
        json!([
            {"path": "CLAUDE.md", "kind": "claude-memory"},
            {"path": "agents/review.md", "kind": "claude-subagent"},
            {"path": "skills/review/SKILL.md", "kind": "claude-skill"}
        ])
    );
    assert_eq!(
        skipped_paths(&result),
        [
            ".claude/settings.json",
            ".mcp.json",
            "plugins/review/skills/review/SKILL.md"
        ]
    );
    let findings = result["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0]["rule"], "WLS004");
    assert_eq!(findings[0]["path"], "skills/review/SKILL.md");
    assert_eq!(findings[0]["host"], "claude-code");
}

#[test]
fn cursor_and_agents_md_classify_their_own_output() {
    let tree = Tree::new();
    tree.file(
        "out/rules/review.mdc",
        "---\ndescription: Review code\n---\nReview code.\n",
    );
    tree.file("out/rules/.mdc", INVALID_SKILL);
    tree.file("out/agents/review.md", AGENT);
    tree.file("out/AGENTS.md", "# Instructions\n\n## Review skill\n");

    let cursor = scan(&tree, "cursor", 0);
    assert_eq!(
        cursor["files_checked"],
        json!([
            {"path": "agents/review.md", "kind": "cursor-agent"},
            {"path": "rules/review.mdc", "kind": "cursor-rule"}
        ])
    );

    let agents_md = scan(&tree, "agents-md", 0);
    assert_eq!(
        agents_md["files_checked"],
        json!([
            {"path": "AGENTS.md", "kind": "agents-md"}
        ])
    );
}

#[test]
fn codex_uses_only_the_emitted_root_for_chain_files_and_layers() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "A".repeat(40_000));
    tree.file(".codex/config.toml", "project_doc_max_bytes = -1\n");
    tree.file("out/AGENTS.md", "Root instructions.\n");
    tree.file("out/.agents/skills/review/SKILL.md", AGENT);
    tree.file("out/.codex/agents/review.toml", "name = 'review'\n");

    let result = scan(&tree, "codex", 0);
    assert_eq!(
        result["files_checked"],
        json!([
            {"path": ".agents/skills/review/SKILL.md", "kind": "agent-skill"},
            {"path": "AGENTS.md", "kind": "agents-md"}
        ])
    );
    assert_eq!(result["findings"], json!([]));
    assert_eq!(skipped_paths(&result), [".codex/agents/review.toml"]);

    tree.file(
        "out/nested/.codex/config.toml",
        "project_doc_max_bytes = 8\n",
    );
    let result = scan(&tree, "codex", 1);
    let finding = &result["findings"][0];
    assert_eq!(result["findings"].as_array().unwrap().len(), 1);
    assert_eq!(finding["rule"], "WLB004");
    assert_eq!(finding["path"], "nested/.codex/config.toml");
    assert!(
        finding["message"]
            .as_str()
            .unwrap()
            .contains("truncated `AGENTS.md`")
    );
}

#[cfg(unix)]
#[test]
fn codex_reads_the_target_of_an_emitted_instruction_link() {
    let tree = Tree::new();
    tree.file("shared.md", "A".repeat(40_000));
    tree.symlink("out/AGENTS.md", "shared.md");

    let result = scan(&tree, "codex", 1);
    assert_eq!(result["findings"][0]["rule"], "WLB004");
    assert_eq!(result["findings"][0]["path"], "AGENTS.md");
}

#[test]
fn emitted_host_overrides_config_hosts_and_uses_invocation_config_rules() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.dir("caller");
    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = ['cursor']\n[rules]\nWLS004 = 'error'\n",
    );
    tree.file(
        "out/weaft-lint.toml",
        "version = 1\n[rules]\nWLS004 = 'off'\n",
    );
    tree.file("out/skills/review/SKILL.md", INVALID_SKILL);

    let output = tree
        .cmd()
        .current_dir(tree.path().join("caller"))
        .args(["--format", "json", "--emitted", "claude-code", "../out"])
        .assert()
        .code(1);
    let result: Value = serde_json::from_slice(&output.get_output().stdout).unwrap();
    assert_eq!(result["findings"][0]["rule"], "WLS004");
    assert_eq!(result["findings"][0]["host"], "claude-code");
    assert_eq!(result["findings"][0]["severity"], "error");
}

#[test]
fn unknown_or_unavailable_emitted_hosts_report_tool_errors() {
    let tree = Tree::new();
    tree.dir("out");

    for host in ["not-a-host", "antigravity"] {
        let result = scan(&tree, host, 2);
        let message = result["error"]["message"].as_str().unwrap();
        assert!(message.contains(host), "{message}");
    }
}

#[test]
fn opencode_checks_its_skill_and_subagent_layouts() {
    let tree = Tree::new();
    tree.file("out/.opencode/skills/review/SKILL.md", INVALID_SKILL);
    tree.file("out/.opencode/agent/review.md", AGENT);
    tree.file("out/agents/review.md", AGENT);

    let result = scan(&tree, "opencode", 0);

    assert_eq!(
        result["files_checked"],
        json!([
            {"path": ".opencode/agent/review.md", "kind": "opencode-agent"},
            {"path": ".opencode/skills/review/SKILL.md", "kind": "opencode-skill"}
        ])
    );
    assert_eq!(result["findings"][0]["rule"], "WLS004");
    assert_eq!(result["findings"][0]["host"], "opencode");
}

#[test]
fn emitted_agents_md_does_not_run_the_configured_codex_rules() {
    let tree = Tree::new();
    tree.file("weaft-lint.toml", "version = 1\nhosts = ['codex']\n");
    tree.file("out/AGENTS.md", "A".repeat(40_000));

    let result = scan(&tree, "agents-md", 0);

    assert_eq!(
        result["files_checked"],
        json!([
            {"path": "AGENTS.md", "kind": "agents-md"}
        ])
    );
    assert_eq!(result["findings"], json!([]));
}

#[cfg(unix)]
#[test]
fn codex_does_not_follow_config_links_outside_the_emitted_root() {
    let tree = Tree::new();
    tree.file(".codex/config.toml", "project_doc_max_bytes = 2\n");
    tree.file("out/AGENTS.md", "Instructions.\n");
    tree.symlink("out/nested/.codex/config.toml", ".codex/config.toml");
    tree.file("out/nested/AGENTS.md", "Nested instructions.\n");

    let result = scan(&tree, "codex", 0);
    assert_eq!(result["findings"], json!([]));

    tree.symlink("out/.codex", ".codex");
    let result = scan(&tree, "codex", 0);
    assert_eq!(result["findings"], json!([]));
}

#[test]
fn a_skipped_toml_agent_is_not_also_listed_as_checked() {
    let tree = Tree::new();
    tree.file(
        "out/.codex/config.toml",
        "project_doc_max_bytes = 5\nproject_doc_fallback_filenames = ['review.toml', 'notes.md']\n",
    );
    tree.file("out/.codex/agents/review.toml", "name = 'review'\n");

    tree.file("out/nested/notes.md", "abc");

    let result = scan(&tree, "codex", 1);

    assert_eq!(result["findings"][0]["rule"], "WLB004");
    assert_eq!(result["findings"][0]["path"], ".codex/agents/review.toml");
    assert_eq!(
        result["files_checked"],
        json!([
            {"path": "nested/notes.md", "kind": "prompt"}
        ])
    );
    assert_eq!(skipped_paths(&result), [".codex/agents/review.toml"]);
}

#[test]
fn text_and_github_summaries_report_unsupported_files() {
    let tree = Tree::new();
    tree.file("out/.codex/agents/review.toml", "name = 'review'\n");

    for format in ["text", "github"] {
        tree.cmd()
            .args(["--format", format, "--emitted", "codex", "out"])
            .assert()
            .success()
            .stdout(predicate::str::contains(
                "skipped \".codex/agents/review.toml\": TOML agent lint is unsupported",
            ));
    }
}
