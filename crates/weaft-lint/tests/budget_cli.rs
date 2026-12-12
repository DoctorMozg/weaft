//! Token budget warnings and their relationship to Codex byte limits.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;

use common::Tree;
use predicates::prelude::*;

/// Start with an isolated checkout for native layout discovery.
fn repo() -> Tree {
    let tree = Tree::new();
    tree.git_dir(".");
    tree
}

/// Each repetition of ` a` is one `cl100k_base` token.
fn skill(name: &str, body_tokens: usize) -> String {
    format!(
        "---\nname: {name}\ndescription: Reviews code changes\n---\n{}",
        " a".repeat(body_tokens)
    )
}

#[test]
fn claude_skill_over_budget_warns_and_strict_escalates() {
    let tree = repo();
    let path = ".claude/skills/reviewer/SKILL.md";
    tree.file(path, skill("reviewer", 8800));
    let message = "[WLB005 host-token-budget]: 8800/8000 tokens (110%) over the claude-code budget";

    tree.cmd()
        .assert()
        .success()
        .stdout(predicate::str::contains(format!("warning{message}")))
        .stdout(predicate::str::contains(format!("  --> {path}\n")))
        .stdout(
            predicate::function(|stdout: &str| {
                stdout.lines().any(|line| {
                    line.strip_prefix("  help: ").is_some_and(|help| {
                        help.contains("heuristic")
                            && help.contains("cl100k_base")
                            && help.contains("approximat")
                    })
                })
            })
            .from_utf8(),
        );

    tree.cmd()
        .arg("--strict")
        .assert()
        .code(1)
        .stdout(predicate::str::contains(format!("error{message}")));
}

#[test]
fn claude_skill_at_or_under_budget_excludes_frontmatter() {
    let tree = repo();
    tree.file(".claude/skills/exact/SKILL.md", skill("exact", 8000));
    tree.file(".claude/skills/under/SKILL.md", skill("under", 7999));

    tree.cmd()
        .arg("--strict")
        .assert()
        .success()
        .stdout("2 files checked, no issues\n");
}

#[test]
fn cursor_rule_only_warns_when_cursor_is_selected() {
    let tree = repo();
    let path = ".cursor/rules/reviewer.mdc";
    tree.file(
        path,
        format!("---\nalwaysApply: false\n---\n{}", " a".repeat(8400)),
    );

    tree.file("weaft-lint.toml", "version = 1\nhosts = [\"cursor\"]\n");
    tree.cmd()
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "warning[WLB005 host-token-budget]: 8400/6000 tokens (140%) over the cursor budget",
        ))
        .stdout(predicate::str::contains(format!("  --> {path}\n")));

    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = [\"claude-code\"]\n",
    );
    tree.cmd()
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[test]
fn cursor_applies_its_skill_budget_as_a_shared_skill_reader() {
    let tree = repo();
    let path = ".agents/skills/reviewer/SKILL.md";
    tree.file(path, skill("reviewer", 6600));

    tree.cmd()
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");

    tree.file("weaft-lint.toml", "version = 1\nhosts = [\"cursor\"]\n");
    tree.cmd()
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "warning[WLB005 host-token-budget]: 6600/6000 tokens (110%) over the cursor budget",
        ))
        .stdout(predicate::str::contains(format!("  --> {path}\n")));
}

#[test]
fn codex_instruction_overflow_remains_a_byte_budget_error() {
    let tree = repo();
    tree.file("weaft-lint.toml", "version = 1\nhosts = [\"codex\"]\n");
    tree.file("AGENTS.md", " a".repeat(20 * 1024));

    tree.cmd()
        .assert()
        .code(1)
        .stdout(predicate::str::contains("error[WLB004 codex-chain-size]"))
        .stdout(predicate::str::contains("WLB005").not());

    tree.file("AGENTS.md", " a".repeat(35_000));

    tree.cmd()
        .assert()
        .code(1)
        .stdout(predicate::str::contains("error[WLB004 codex-chain-size]"))
        .stdout(predicate::str::contains("WLB005").not());
}
