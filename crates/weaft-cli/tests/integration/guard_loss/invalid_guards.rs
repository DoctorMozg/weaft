//! Recognized guards with values no host can apply.

use super::*;

fn invalid(fixture: &Fixture, expected: &[Loss<'_>]) {
    let build = fixture.build(&[]).exits(0);
    build.has_losses("warning", expected);
    for line in build.guard_lines() {
        assert!(line.to_lowercase().contains("invalid"), "{line}");
    }
}

#[test]
fn an_invalid_skill_value_is_reported_on_every_target() {
    for (fields, path) in [
        (
            "disable-model-invocation: \"true\"\n",
            "disable-model-invocation",
        ),
        ("user_invocable: \"false\"\n", "user_invocable"),
        ("context: Fork\n", "context"),
    ] {
        let fixture = Fixture::flat("claude-code, cursor", "");
        fixture.skill("", "manual", fields);
        invalid(
            &fixture,
            &[
                Loss("manual", "claude-code", path),
                Loss("manual", "cursor", path),
            ],
        );
    }
}

#[test]
fn a_misspelled_permission_mode_is_reported_on_every_target() {
    let fixture = Fixture::flat("claude-code, cursor", "");
    fixture.agent("", "rev", "permissionMode: dontask\n");
    invalid(
        &fixture,
        &[
            Loss("rev", "claude-code", "permissionMode"),
            Loss("rev", "cursor", "permissionMode"),
        ],
    );
}

#[test]
fn disagreeing_aliases_report_one_invalid_guard_per_target() {
    let fixture = Fixture::flat("claude-code, cursor", "");
    fixture.skill(
        "",
        "manual",
        "disable-model-invocation: true\ndisable_model_invocation: false\n",
    );
    let build = fixture.build(&[]).exits(0);
    let lines = build.guard_lines();
    assert_eq!(lines.len(), 2, "{}", build.stderr);
    for host in ["claude-code", "cursor"] {
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.starts_with("warning[")
                    && line.contains(&format!("(manual → {host}"))
                    && line.to_lowercase().contains("invalid"))
                .count(),
            1,
            "{host}: {}",
            build.stderr
        );
    }
}
