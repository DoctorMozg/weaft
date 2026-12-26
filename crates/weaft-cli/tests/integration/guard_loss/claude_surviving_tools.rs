//! Claude Code tools that survive a read-only flag, an allowlist or added memory.

use super::*;

/// Builds and lints one Claude agent; both must report exactly `expected`.
fn check(fields: &str, expected: &[&str]) -> Run {
    let fixture = Fixture::flat("claude-code", "");
    fixture.agent("", "rev", fields);
    let losses: Vec<_> = expected
        .iter()
        .map(|path| Loss("rev", "claude-code", path))
        .collect();
    fixture.build(&[]).exits(0).has_losses("warning", &losses);
    let lint = fixture.run("lint", &[]).exits(0);
    lint.has_losses("warning", &losses);
    lint
}

#[test]
fn readonly_is_partial_while_a_surviving_tool_can_write() {
    let lint = check("readonly: true\ntools: [Read, Bash]\n", &["readonly"]);
    assert_eq!(lint.lines("warning", "WLC004").len(), 1, "{}", lint.stderr);
    check("readonly: true\n", &["readonly"]);
}

#[test]
fn an_effective_denial_completes_readonly() {
    check(
        "readonly: true\ntools: [Read, Bash]\ndisallowedTools: [Bash]\n",
        &[],
    );
}

#[test]
fn memory_adds_tools_outside_the_allowlist_until_they_are_denied() {
    let memory = "tools: [Grep]\ntargets:\n  claude-code: {memory: project}\n";
    check(memory, &["tools"]);
    check(
        &format!("disallowedTools: [Read, Write, Edit]\n{memory}"),
        &[],
    );
}

#[test]
fn an_empty_allowlist_is_unverified() {
    check("tools: []\n", &["tools"]);
}

#[test]
fn an_exact_allowlist_is_enforced() {
    check("tools: [Read, Grep]\n", &[]);
}
