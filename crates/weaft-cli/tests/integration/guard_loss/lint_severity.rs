//! WLC019 under the lint configuration, beside the rules that already report these fields.

use super::*;

pub(super) const TWO_HOSTS: &str = "claude-code, cursor";

const LOSS: [Loss<'_>; 1] = [Loss("reader", "cursor", "tools")];

pub(super) fn reader(lint: &str) -> Fixture {
    let fixture = Fixture::flat(TWO_HOSTS, &format!("lint: {lint}\n"));
    fixture.agent("", "reader", READER);
    fixture
}

pub(super) const SILENCED: [&str; 3] = [
    "{rules: {WLC019: off}}",
    "{rules: {WLC: off}}",
    "{allow: {WLC019: [subagent:reader]}}",
];

/// `reader` beside a skill over Cursor's token budget.
pub(super) fn over_budget() -> Fixture {
    let fixture = reader("{}");
    fixture.source(
        "skills/long/SKILL.md",
        "long",
        "",
        &"alpha beta gamma delta\n".repeat(2_500),
    );
    fixture
}

/// The distinct rules behind the error lines of a run.
pub(super) fn error_rules(run: &Run) -> Vec<&str> {
    let mut rules: Vec<_> = run
        .stderr
        .lines()
        .filter_map(|line| line.strip_prefix("error[")?.split(' ').next())
        .collect();
    rules.sort_unstable();
    rules.dedup();
    rules
}

#[test]
fn levels_and_allowances_silence_ordinary_findings() {
    for config in SILENCED {
        let lint = reader(config).run("lint", &[]).exits(0);
        lint.has_no_losses();
        assert!(
            !lint.stderr.contains("[WLF"),
            "the configuration names a known rule: {}",
            lint.stderr
        );
    }
}

#[test]
fn an_error_level_gates_ordinary_lint() {
    let lint = reader("{rules: {WLC019: error}}").run("lint", &[]).exits(1);
    lint.has_losses("error", &LOSS);
}

#[test]
fn a_wlc003_error_gate_keeps_working_beside_the_new_warning() {
    let defaults = reader("{}").run("lint", &[]).exits(0);
    assert_eq!(
        defaults.lines("warning", "WLC003").len(),
        1,
        "{}",
        defaults.stderr
    );
    defaults.has_losses("warning", &LOSS);

    let gated = reader("{rules: {WLC003: error}}").run("lint", &[]).exits(1);
    assert_eq!(gated.lines("error", "WLC003").len(), 1, "{}", gated.stderr);
    gated.has_losses("warning", &LOSS);
}

#[test]
fn a_wlc003_allowance_leaves_the_guard_finding_visible() {
    let lint = reader("{allow: {WLC003: [subagent:reader]}}")
        .run("lint", &[])
        .exits(0);
    assert!(
        lint.lines("warning", "WLC003").is_empty(),
        "{}",
        lint.stderr
    );
    lint.has_losses("warning", &LOSS);
}

#[test]
fn ordinary_strict_lint_does_not_escalate_a_guard_loss() {
    let lint = over_budget().run("lint", &["--strict"]).exits(1);
    assert_eq!(error_rules(&lint), ["WLB001"], "{}", lint.stderr);
    lint.has_losses("warning", &LOSS);
}
