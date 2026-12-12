//! Text diagnostics and exit codes for malformed frontmatter.

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;

use common::Tree;
use predicates::prelude::*;

/// The invalid token is on the third YAML line and starts in column six.
const INVALID_FRONTMATTER: &str =
    "---\nname: example\ndescription: Example\nbad: @\n---\n# Example\n";

#[test]
fn malformed_claude_subagent_exits_one_and_reports_the_file_location() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file(".claude/agents/x.md", INVALID_FRONTMATTER);

    tree.cmd()
        .assert()
        .code(1)
        .stdout(
            predicate::function(|stdout: &str| {
                stdout.lines().any(|line| {
                    line.strip_prefix("error[WLS004 yaml-parse]: ")
                        .is_some_and(|message| {
                            let message = message.to_ascii_lowercase();
                            message.contains("yaml")
                                || message.contains("frontmatter")
                                || message.contains("token")
                        })
                })
            })
            .from_utf8(),
        )
        .stdout(predicate::str::contains("  --> .claude/agents/x.md:4:6\n"))
        .stdout(
            predicate::function(|stdout: &str| {
                stdout.lines().any(|line| {
                    line.strip_prefix("  help: ")
                        .is_some_and(|help| help.contains("skip") && help.contains("subagent"))
                })
            })
            .from_utf8(),
        )
        .stdout(predicate::str::ends_with("1 error, 0 warnings in 1 file\n"));
}

#[test]
fn malformed_claude_skill_warns_and_exits_zero() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file(".claude/skills/example/SKILL.md", INVALID_FRONTMATTER);

    tree.cmd()
        .assert()
        .success()
        .stdout(predicate::str::contains("warning[WLS004 yaml-parse]: "))
        .stdout(
            predicate::function(|stdout: &str| {
                stdout.lines().any(|line| {
                    line.strip_prefix("  help: ")
                        .is_some_and(|help| help.contains("degrad"))
                })
            })
            .from_utf8(),
        )
        .stdout(predicate::str::ends_with("0 errors, 1 warning in 1 file\n"));
}

#[test]
fn strict_promotes_a_malformed_claude_skill_to_an_error() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file(".claude/skills/example/SKILL.md", INVALID_FRONTMATTER);

    tree.cmd()
        .arg("--strict")
        .assert()
        .code(1)
        .stdout(predicate::str::contains("error[WLS004 yaml-parse]: "))
        .stdout(predicate::str::ends_with("1 error, 0 warnings in 1 file\n"));
}

#[test]
fn malformed_claude_command_and_rules_and_cursor_and_opencode_agents_warn() {
    let tree = Tree::new();
    tree.git_dir(".");
    let paths = [
        ".claude/commands/example.md",
        ".claude/rules/example.md",
        ".cursor/agents/example.md",
        ".cursor/rules/example.mdc",
        ".opencode/agent/example.md",
        ".opencode/skills/example/SKILL.md",
    ];
    for path in paths {
        tree.file(path, INVALID_FRONTMATTER);
    }

    let mut result = tree
        .cmd()
        .assert()
        .success()
        .stdout(predicate::str::contains("warning[WLS004 yaml-parse]: ").count(paths.len()))
        .stdout(predicate::str::ends_with(
            "0 errors, 6 warnings in 6 files\n",
        ));
    for path in paths {
        result = result.stdout(predicate::str::contains(format!("  --> {path}:4:6\n")));
    }
}

#[test]
fn malformed_instruction_files_and_agent_skill_report_yaml_findings() {
    let tree = Tree::new();
    tree.git_dir(".");
    let paths = [
        "CLAUDE.md",
        "AGENTS.md",
        "AGENTS.override.md",
        ".agents/skills/example/SKILL.md",
    ];
    for path in paths {
        tree.file(path, INVALID_FRONTMATTER);
    }

    let mut result = tree
        .cmd()
        .assert()
        .code(predicate::in_iter([0, 1]))
        .stdout(predicate::str::contains("[WLS004 yaml-parse]: ").count(paths.len()));
    for path in paths {
        result = result.stdout(predicate::str::contains(format!("  --> {path}:4:6\n")).count(1));
    }
}

#[test]
fn malformed_prompt_uses_its_own_yaml_finding() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("prompt.md", INVALID_FRONTMATTER);

    tree.cmd()
        .args(["--strict", "prompt.md"])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("error[WLM001 prompt-frontmatter-parse]: ").count(1))
        .stdout(predicate::str::contains("  --> prompt.md:4:6\n"))
        .stdout(predicate::str::contains("WLS004").not());
}

#[test]
fn empty_checkout_is_a_tool_failure() {
    let tree = Tree::new();
    tree.git_dir(".");

    tree.cmd()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no files found"));
}
