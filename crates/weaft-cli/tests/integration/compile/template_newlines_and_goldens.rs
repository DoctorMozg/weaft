use super::*;

fn render_newline_fixture(body: &str, includes: &[(&str, &str)]) -> String {
    let (_scratch, project) = newline_fixture(body, includes);
    let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");
    render_project_artifact(&project, skill, &AGENTS_MD)
}

#[test]
fn phase_include_preserves_trailing_newlines_inside_skill() {
    let out = render_newline_fixture(
        "Before\n{% include \"phases/step.md\" %}After",
        &[(
            "skills/newlines/phases/step.md",
            "Phase {{ project.name }}\n\n",
        )],
    );
    assert_eq!(out.as_bytes(), b"Before\nPhase newline-fixture\n\nAfter");
}

#[test]
fn fragment_includes_preserve_authored_trailing_newlines_inside_skill() {
    let out = render_newline_fixture(
        "Before\n{% include \"fragments/spaced.md\" %}{% include \"fragments/inline.md\" %}After",
        &[
            ("fragments/spaced.md", "Shared {{ project.name }}\n\n"),
            ("fragments/inline.md", "Inline "),
        ],
    );
    assert_eq!(
        out.as_bytes(),
        b"Before\nShared newline-fixture\n\nInline After"
    );
}

#[test]
fn captured_template_newlines_match_across_line_endings() {
    let body = concat!(
        "{% set phase %}{% include \"phases/step.md\" %}{% endset %}",
        "{% set fragment %}{% include \"fragments/step.md\" %}{% endset %}",
        "{% set root %}Root\n{% endset %}",
        "{{ phase | length }},{{ fragment | length }},{{ root | length }}\n",
    );
    for ending in ["\n", "\r\n"] {
        let body = body.replace('\n', ending);
        let phase = format!("Phase{ending}");
        let fragment = format!("Fragment{ending}");
        let out = render_newline_fixture(
            &body,
            &[
                ("skills/newlines/phases/step.md", &phase),
                ("fragments/step.md", &fragment),
            ],
        );
        assert_eq!(out, "6,9,5\n", "line ending: {ending:?}");
    }
}

#[test]
fn root_template_preserves_its_trailing_newline() {
    let out = render_newline_fixture("Hello {{ project.name }}\n", &[]);
    assert_eq!(out.as_bytes(), b"Hello newline-fixture\n");
}

#[test]
fn explicit_trim_operators_remove_whitespace_and_final_newlines() {
    let out = render_newline_fixture("{% if true -%}\n  Trimmed \n{%- endif -%}\n\n", &[]);
    assert_eq!(out.as_bytes(), b"Trimmed");
}

#[test]
fn agents_md_plain_markdown_emits_exactly_one_trailing_newline() {
    let (_scratch, project) = newline_fixture("Hello {{ project.name }} \n\t\n\n", &[]);
    let out = compile_project_artifact(&project, "agents-md", ArtifactKind::Skill, "newlines");
    assert_eq!(out.as_bytes(), b"Hello newline-fixture\n");
}

#[test]
fn safe_deleter_claude_code() {
    insta::assert_snapshot!(skill_output("claude-code", "safe-deleter"));
}

#[test]
fn safe_deleter_cursor() {
    insta::assert_snapshot!(skill_output("cursor", "safe-deleter"));
}

#[test]
fn hello_agents_md() {
    insta::assert_snapshot!(skill_output("agents-md", "hello"));
}

#[test]
fn code_reviewer_claude_code() {
    insta::assert_snapshot!(agent_output("claude-code", "code-reviewer"));
}

#[test]
fn code_reviewer_cursor() {
    insta::assert_snapshot!(agent_output("cursor", "code-reviewer"));
}

/// The two demos must actually differ — guard against a regression that collapses them.
#[test]
fn targets_produce_different_output() {
    assert_ne!(
        skill_output("claude-code", "safe-deleter"),
        skill_output("cursor", "safe-deleter"),
        "skill output should differ across targets"
    );
    assert_ne!(
        agent_output("claude-code", "code-reviewer"),
        agent_output("cursor", "code-reviewer"),
        "subagent output should differ across targets"
    );
}
