use super::fixtures::*;
use serde_json::json;

fn rejected(tag: &str, host: &str, overrides: &str, path: &str) {
    let fixture = flat_api_fixture(tag, overrides);
    let project = fixture.load();
    let errors = errors(select_flat(&project, "reviewer", host, &[]));
    assert_conditional_error(&errors, path, host, "reviewer");
}

#[test]
fn null_and_non_mapping_when_blocks_are_rejected() {
    rejected(
        "when-null",
        "codex",
        "  codex: {when: null}\n",
        "targets.codex.when",
    );
    rejected(
        "when-list",
        "codex",
        "  codex: {when: [fast]}\n",
        "targets.codex.when",
    );
    rejected(
        "when-scalar-branch",
        "codex",
        "  codex: {when: {fast: gpt-6.2-sol}}\n",
        "targets.codex.when.fast",
    );
}

#[test]
fn nested_when_is_rejected() {
    rejected(
        "nested",
        "codex",
        "  codex:\n    when:\n      fast:\n        when:\n          deep: {model: gpt-6.2-sol}\n",
        "targets.codex.when.fast.when",
    );
}

#[test]
fn undeclared_and_non_boolean_names_are_rejected() {
    rejected(
        "undeclared",
        "codex",
        "  codex: {when: {ghost: {model: gpt-6.2-sol}}}\n",
        "targets.codex.when.ghost",
    );
    rejected(
        "non-boolean",
        "codex",
        "  codex: {when: {tone: {model: gpt-6.2-sol}}}\n",
        "targets.codex.when.tone",
    );
}

#[test]
fn inactive_malformed_cursor_always_apply_is_rejected() {
    let fixture = flat_fixture("cursor-always", "cursor");
    fixture.source(
        SKILL,
        "Reviews.",
        "targets:\n  cursor:\n    when:\n      fast: {always_apply: \"yes\"}\n",
        "Review.",
    );
    let project = fixture.load();
    let errors = errors(select_flat(&project, "review", "cursor", &[]));
    assert_conditional_error(
        &errors,
        "targets.cursor.when.fast.always_apply",
        "cursor",
        "review",
    );
}

#[test]
fn malformed_claude_subagent_tools_are_rejected_even_when_inactive() {
    for (tag, tools) in [
        ("tools-empty", "[]"),
        ("tools-mixed", "[Read, 3]"),
        ("tools-blank-item", "[Read, \"\"]"),
        ("tools-scalar", "Read"),
        ("tools-null", "null"),
    ] {
        rejected(
            tag,
            "claude-code",
            &format!("  claude-code:\n    when:\n      fast: {{tools: {tools}}}\n"),
            "targets.claude-code.when.fast.tools",
        );
    }
    rejected(
        "tools-direct-empty",
        "claude-code",
        "  claude-code: {tools: []}\n",
        "targets.claude-code.tools",
    );
}

#[test]
fn blank_override_descriptions_are_rejected() {
    rejected(
        "blank-conditional",
        "codex",
        "  codex:\n    when:\n      fast: {description: \"   \"}\n",
        "targets.codex.when.fast.description",
    );
    rejected(
        "blank-direct",
        "codex",
        "  codex: {description: \"\"}\n",
        "targets.codex.description",
    );
}

#[test]
fn claude_skill_allowed_tools_accepts_string_and_list_forms() {
    let fixture = flat_fixture("allowed-tools", "claude-code");
    for (allowed, valid) in [
        ("\"Read, Grep\"", true),
        ("[Read, Grep]", true),
        ("3", false),
    ] {
        fixture.source(
            SKILL,
            "Reviews.",
            &format!(
                "targets:\n  claude-code:\n    when:\n      fast: {{allowed_tools: {allowed}}}\n"
            ),
            "Review.",
        );
        let project = fixture.load();
        let result = select_flat(&project, "review", "claude-code", &[]);
        if valid {
            view(result);
        } else {
            assert_conditional_error(
                &errors(result),
                "targets.claude-code.when.fast.allowed_tools",
                "claude-code",
                "review",
            );
        }
    }
}

/// Typed conditional Claude metadata, `false` included, selects in either branch state, and
/// direct values keep their unchecked compatibility.
#[test]
fn typed_claude_metadata_conditions_select_and_direct_values_stay_unchecked() {
    let fixture = flat_fixture("claude-metadata-admitted", "claude-code");
    fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    max_turns: \"8\"\n    when:\n      fast: {max_turns: 3, color: red, omit_claude_md: false, memory: project, isolation: worktree}\n      deep: {omit_claude_md: true, max_turns: -1}\n",
        );
    fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code:\n    user_invocable: \"no\"\n    when:\n      fast: {argument_hint: \"\", disable_model_invocation: false, user_invocable: false}\n",
            "Review.",
        );
    let project = fixture.load();
    let select = |name, params| view(select_flat(&project, name, "claude-code", params));
    let base_agent = select("reviewer", &[]);
    let base_skill = select("review", &[]);
    let fast = [("fast", "true")];
    let fast_agent = select("reviewer", &fast);
    let fast_skill = select("review", &fast);
    assert_eq!(get(&base_agent, "max_turns"), Some(json!("8")));
    assert_eq!(get(&base_skill, "user_invocable"), Some(json!("no")));
    assert_eq!(get(&fast_agent, "omit_claude_md"), Some(json!(false)));
    assert_eq!(get(&fast_agent, "max_turns"), Some(json!(3)));
    assert_eq!(get(&fast_skill, "user_invocable"), Some(json!(false)));
    assert_eq!(
        get(&fast_skill, "disable_model_invocation"),
        Some(json!(false))
    );
}
