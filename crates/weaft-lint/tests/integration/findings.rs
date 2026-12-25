//! Text diagnostics and exit codes for malformed frontmatter.

use crate::support::Project;

use predicates::prelude::*;

/// The invalid token is on the third YAML line and starts in column six.
const INVALID_FRONTMATTER: &str =
    "---\nname: example\ndescription: Example\nbad: @\n---\n# Example\n";

/// One YAML finding followed by exactly `rest`. The parser words the reason in between.
fn yaml_report(severity: &str, rest: &str) -> impl Predicate<str> {
    let start = format!("{severity}[WLS004 yaml-parse]: Invalid YAML frontmatter: ");
    let rest = rest.to_owned();
    predicate::function(move |stdout: &str| {
        stdout
            .strip_prefix(&start)
            .and_then(|report| report.split_once('\n'))
            .is_some_and(|(reason, tail)| !reason.is_empty() && tail == rest)
    })
}

#[test]
fn malformed_claude_subagent_exits_one_and_reports_the_file_location() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(".claude/agents/x.md", INVALID_FRONTMATTER);

    tree.cmd().assert().code(1).stdout(yaml_report("error", concat!(
        "  --> .claude/agents/x.md:4:6\n",
        "  help: Hard requirement. Fix the YAML frontmatter. Claude Code skips this subagent.\n",
        "1 error, 0 warnings in 1 file\n",
    )));
}

#[test]
fn malformed_claude_skill_warns_and_exits_zero() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(".claude/skills/example/SKILL.md", INVALID_FRONTMATTER);

    tree.cmd().assert().success().stdout(yaml_report(
        "warning",
        concat!(
            "  --> .claude/skills/example/SKILL.md:4:6\n",
            "  help: Recommendation. Fix the YAML frontmatter. ",
            "Claude Code loads this file in a degraded state.\n",
            "0 errors, 1 warning in 1 file\n",
        ),
    ));
}

#[test]
fn strict_promotes_a_malformed_claude_skill_to_an_error() {
    let tree = Project::new();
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
    let tree = Project::new();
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
    let tree = Project::new();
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
        .success()
        .stdout(predicate::str::contains("warning[WLS004 yaml-parse]: ").count(paths.len()))
        .stdout(predicate::str::ends_with(
            "0 errors, 4 warnings in 4 files\n",
        ));
    for path in paths {
        result = result.stdout(predicate::str::contains(format!("  --> {path}:4:6\n")).count(1));
    }
}

#[test]
fn malformed_prompt_uses_its_own_yaml_finding() {
    let tree = Project::new();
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
    let tree = Project::new();
    tree.git_dir(".");

    tree.cmd().assert().code(2).stdout("").stderr(
        predicate::str::starts_with("weaft-lint: no files found under ").and(
            predicate::str::ends_with("(use --allow-empty to allow an empty scan)\n"),
        ),
    );
}
