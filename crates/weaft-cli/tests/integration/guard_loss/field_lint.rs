//! WLC005 recognizes the guard positions Claude Code output reads.

use super::*;

fn unknown_fields(fixture: &Fixture) -> Vec<String> {
    let lint = fixture.run("lint", &[]).exits(0);
    lint.lines("warning", "WLC005")
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[test]
fn top_level_guards_are_known_and_other_keys_stay_unknown() {
    let fixture = Fixture::flat("claude-code", "");
    for (name, fields) in [
        (
            "hyphens",
            "disable-model-invocation: true\nuser-invocable: false\ndisallowed-tools: [Write]\n",
        ),
        (
            "underscores",
            "disable_model_invocation: true\nuser_invocable: false\ndisallowed_tools: [Write]\n",
        ),
    ] {
        fixture.skill("", name, fields);
    }
    fixture.skill(
        "",
        "forked",
        &format!(
            "context: fork\nagent: Explore\npaths: [\"src/**\"]\nargument_hint: \"[x]\"\n{HOOKS}"
        ),
    );
    fixture.agent(
        "",
        "camel",
        &format!("disallowedTools: [Write]\npermissionMode: plan\n{HOOKS}"),
    );
    fixture.agent(
        "",
        "snake",
        "disallowed_tools: [Write]\npermission_mode: plan\nmax_turns: 3\n",
    );
    let unknown = unknown_fields(&fixture);
    assert_eq!(unknown.len(), 2, "{unknown:#?}");
    for key in ["`argument_hint`", "`max_turns`"] {
        assert!(
            unknown.iter().any(|line| line.contains(key)),
            "{key}: {unknown:#?}"
        );
    }
}

#[test]
fn an_unread_override_spelling_suggests_the_supported_one() {
    let fixture = Fixture::flat("claude-code", "");
    fixture.agent(
        "",
        "rev",
        "targets:\n  claude-code: {disallowedTools: [Write]}\n",
    );
    let lint = fixture.run("lint", &[]).exits(0);
    let unknown = lint.lines("warning", "WLC005");
    assert_eq!(unknown.len(), 1, "{}", lint.stderr);
    assert!(
        unknown[0].contains("targets.claude-code.disallowedTools"),
        "{}",
        lint.stderr
    );
    assert!(lint.stderr.contains("disallowed_tools"), "{}", lint.stderr);
}
