//! Which authored block decides an activation guard on hosts other than Claude Code.

use super::*;

const OTHERS: [&str; 2] = ["cursor", "agents-md"];

fn elsewhere(path: &str) -> [Loss<'_>; 2] {
    OTHERS.map(|host| Loss("manual", host, path))
}

fn skill_build(hosts: &str, fields: &str, params: &[&str]) -> (Fixture, Run) {
    let fixture = Fixture::flat(hosts, "");
    fixture.skill("", "manual", fields);
    let build = fixture.build(params).exits(0);
    (fixture, build)
}

#[test]
fn a_claude_only_activation_guard_is_reported_on_the_other_hosts() {
    for (key, value) in [
        ("disable_model_invocation", true),
        ("user_invocable", false),
    ] {
        let (_, build) = skill_build(
            ALL_HOSTS,
            &format!("targets:\n  claude-code: {{{key}: {value}}}\n"),
            &[],
        );
        let path = format!("targets.claude-code.{key}");
        build.has_losses("warning", &elsewhere(&path));
    }
}

#[test]
fn a_conditional_claude_guard_counts_only_while_its_branch_is_active() {
    let fields =
        "targets:\n  claude-code:\n    when:\n      live: {disable_model_invocation: true}\n";
    let (_, live) = skill_build(ALL_HOSTS, fields, &["--param", "live=true"]);
    live.has_losses("warning", &elsewhere(LIVE_PATH));
    let (_, idle) = skill_build(ALL_HOSTS, fields, &["--param", "live=false"]);
    idle.has_no_losses();
}

#[test]
fn an_explicit_portable_value_replaces_the_claude_fallback() {
    for (portable, claude) in [
        (
            "disable-model-invocation: false",
            "disable_model_invocation: true",
        ),
        ("user_invocable: true", "user_invocable: false"),
    ] {
        let (_, build) = skill_build(
            ALL_HOSTS,
            &format!("{portable}\ntargets:\n  claude-code: {{{claude}}}\n"),
            &[],
        );
        build.has_no_losses();
    }
}

#[test]
fn a_claude_override_cannot_cancel_the_portable_guard_elsewhere() {
    let (fixture, build) = skill_build(
        "claude-code, cursor",
        "disable-model-invocation: true\ntargets:\n  claude-code: {disable_model_invocation: false}\n",
        &[],
    );
    let emitted = fixture.emitted("out/claude-code/skills/manual/SKILL.md");
    assert_eq!(emitted["disable-model-invocation"], false, "{emitted}");
    build.has_losses(
        "warning",
        &[Loss("manual", "cursor", "disable-model-invocation")],
    );
}

#[test]
fn an_unread_override_spelling_enforces_nothing() {
    let path = "targets.claude-code.disable-model-invocation";
    let (_, build) = skill_build(
        "claude-code, cursor",
        "targets:\n  claude-code: {disable-model-invocation: true}\n",
        &[],
    );
    build.has_losses(
        "warning",
        &[
            Loss("manual", "claude-code", path),
            Loss("manual", "cursor", path),
        ],
    );
}

#[test]
fn another_host_block_does_not_hide_the_claude_guard() {
    let (_, build) = skill_build(
        "claude-code, cursor",
        "targets:\n  claude-code: {disable_model_invocation: true}\n  cursor: {always_apply: false}\n",
        &[],
    );
    build.has_losses("warning", &[Loss("manual", "cursor", CLAUDE_PATH)]);
}

#[test]
fn identical_aliases_count_once() {
    let (_, build) = skill_build(
        "claude-code, cursor",
        "disable-model-invocation: true\ndisable_model_invocation: true\n",
        &[],
    );
    let lines = build.guard_lines();
    assert_eq!(lines.len(), 1, "{}", build.stderr);
    assert!(lines[0].contains("(manual → cursor"), "{}", build.stderr);
}

#[test]
fn unresolved_claude_branches_report_only_values_that_may_apply() {
    for case in &UNRESOLVED {
        let fixture = case.fixture();
        let build = fixture.build(case.params).exits(0);
        assert!(
            fixture.exists("out/cursor/rules/manual.mdc"),
            "{}",
            case.label
        );
        case.check(&build, "warning");
    }
}

#[test]
fn both_activation_guards_report_beside_a_malformed_branch() {
    let fixture = Fixture::flat("cursor", "");
    fixture.skill(
        "",
        "manual",
        "targets:\n  claude-code: {disable_model_invocation: true, user_invocable: false, when: []}\n",
    );
    fixture.build(&[]).exits(0).has_losses(
        "warning",
        &[
            Loss("manual", "cursor", CLAUDE_PATH),
            Loss("manual", "cursor", "targets.claude-code.user_invocable"),
        ],
    );
}

#[test]
fn competing_active_branches_report_one_guard_off_claude_and_wlc016_on_claude() {
    let fields = "targets:\n  claude-code:\n    when:\n      live: {disable_model_invocation: true}\n      other: {disable_model_invocation: true}\n";
    let fixture = Fixture::flat("claude-code, cursor", "");
    fixture.skill("", "manual", fields);
    let both = ["--param", "live=true", "--param", "other=true"];

    let cursor = fixture
        .build(&[&["--target", "cursor"][..], &both].concat())
        .exits(0);
    let lines = cursor.guard_lines();
    assert_eq!(lines.len(), 1, "{}", cursor.stderr);
    assert!(
        lines[0].contains("(manual → cursor") && lines[0].contains("targets.claude-code.when."),
        "{}",
        cursor.stderr
    );

    let claude = fixture
        .build(&[&["--target", "claude-code"][..], &both].concat())
        .exits(1);
    assert_eq!(
        claude.lines("error", "WLC016").len(),
        1,
        "{}",
        claude.stderr
    );
    claude.has_no_losses();
}
