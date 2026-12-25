use super::*;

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
fn an_ad_hoc_param_does_not_declare_a_when_name() {
    let fixture = flat_api_fixture("ad-hoc", "  codex: {when: {ghost: {model: gpt-6.2-sol}}}\n");
    let project = fixture.load();
    let errors = errors(select_flat(
        &project,
        "reviewer",
        "codex",
        &[("ghost", "true")],
    ));
    assert_conditional_error(&errors, "targets.codex.when.ghost", "codex", "reviewer");

    let build = run({
        let mut command = fixture.build("dist");
        command.args(["--target", "codex", "--param", "ghost=true"]);
        command
    });
    assert_eq!(build.code, Some(1), "{}", build.stderr);
    assert!(
        lines_with(&build.stderr, "WLC016")
            .iter()
            .any(|line| line.contains("targets.codex.when.ghost") && line.contains("reviewer")),
        "{}",
        build.stderr
    );
    assert!(!fixture.0.join("dist").join(CODEX_AGENT).exists());
}

#[test]
fn duplicate_active_writers_fail_build_and_lint() {
    let block = "targets:\n  codex:\n    when:\n      deep: {description: Deep review.}\n      quick: {description: Quick review.}\n";
    let names_both = |stderr: &str| {
        let findings = lines_with(stderr, "WLC016");
        assert_eq!(findings.len(), 1, "{stderr}");
        for part in ["deep", "quick", "description", "reviewer", "codex"] {
            assert!(findings[0].contains(part), "{part}: {stderr}");
        }
    };

    let fixture = flat_fixture("duplicate-build", "codex");
    fixture.agent("reviewer", block);
    fixture
        .build("single")
        .args(["--param", "deep=true"])
        .assert()
        .success();
    let build = run({
        let mut command = fixture.build("both");
        command.args(["--param", "deep=true", "--param", "quick=true"]);
        command
    });
    assert_eq!(build.code, Some(1), "{}", build.stderr);
    names_both(&build.stderr);
    assert!(!fixture.0.join("both").join(CODEX_AGENT).exists());

    let defaults = Fixture::new(
        "duplicate-lint",
        "targets: {supported: [codex]}\nparameters:\n  deep: {type: bool, default: true}\n  quick: {type: bool, default: true}\n",
    );
    defaults.agent("reviewer", block);
    let lint = run(defaults.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    names_both(&lint.stderr);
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
fn conditional_cursor_globs_are_rejected_even_when_inactive() {
    for (tag, globs) in [
        ("globs-string", "\"src/**/*.rs\""),
        ("globs-list", "[\"src/**/*.rs\", \"tests/**\"]"),
    ] {
        let fixture = flat_fixture(tag, "cursor");
        fixture.source(
            SKILL,
            "Reviews.",
            &format!("targets:\n  cursor:\n    when:\n      fast: {{globs: {globs}}}\n"),
            "Review.",
        );
        let project = fixture.load();
        for overrides in [&[][..], &[("fast", "true")][..]] {
            let errors = errors(select_flat(&project, "review", "cursor", overrides));
            assert_conditional_error(
                &errors,
                "targets.cursor.when.fast.globs",
                "cursor",
                "review",
            );
        }

        let lint = run(fixture.cmd("lint"));
        assert_eq!(lint.code, Some(1), "{}", lint.stderr);
        let mentions = lines_with(&lint.stderr, "targets.cursor.when.fast.globs");
        assert_eq!(mentions.len(), 1, "{}", lint.stderr);
        assert!(mentions[0].contains("WLC016"), "{}", lint.stderr);
    }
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

/// ADR-0031 D3: the conditional Claude metadata rows take their receiving type even in an
/// inactive branch.
#[test]
fn claude_metadata_conditions_need_their_receiving_type_even_when_inactive() {
    let fixture = flat_fixture("claude-metadata-types", "claude-code");
    fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    when:\n      fast: {max_turns: \"8\", color: [yellow], omit_claude_md: \"true\", memory: true, isolation: null}\n      deep: {max_turns: 1.5}\n",
        );
    fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code:\n    when:\n      fast: {argument_hint: [path], disable_model_invocation: \"true\", user_invocable: 0}\n",
            "Review.",
        );
    let project = fixture.load();
    let agent_errors = errors(select_flat(&project, "reviewer", "claude-code", &[]));
    assert_eq!(agent_errors.len(), 6, "{agent_errors:?}");
    for leaf in [
        "fast.max_turns",
        "deep.max_turns",
        "fast.color",
        "fast.omit_claude_md",
        "fast.memory",
        "fast.isolation",
    ] {
        let path = format!("targets.claude-code.when.{leaf}");
        assert_conditional_error(&agent_errors, &path, "claude-code", "reviewer");
    }

    let skill_errors = errors(select_flat(&project, "review", "claude-code", &[]));
    assert_eq!(skill_errors.len(), 3, "{skill_errors:?}");
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    for key in [
        "argument_hint",
        "disable_model_invocation",
        "user_invocable",
    ] {
        let path = format!("targets.claude-code.when.fast.{key}");
        assert_conditional_error(&skill_errors, &path, "claude-code", "review");
        field_lint_support::assert_one_finding(
            &lint.stderr,
            "error[WLC016 ",
            &path,
            Some(&field_lint_support::context("review", "claude-code", SKILL)),
        );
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

#[test]
fn a_valid_conditional_always_apply_selects_the_cursor_value() {
    let fixture = flat_fixture("cursor-valid", "cursor");
    fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  cursor:\n    always_apply: false\n    when:\n      fast: {always_apply: true}\n",
            "Review.",
        );
    fixture.build("base").assert().success();
    let base = fixture.read("base/cursor/rules/review.mdc");
    assert_eq!(field(&base, "alwaysApply"), Some("false"), "{base}");
    fixture
        .build("fast")
        .args(["--param", "fast=true"])
        .assert()
        .success();
    let fast = fixture.read("fast/cursor/rules/review.mdc");
    assert_eq!(field(&fast, "alwaysApply"), Some("true"), "{fast}");
}

/// Bytes emitted for direct `targets.cursor.globs` before conditional selection existed.
#[test]
fn direct_cursor_globs_keep_their_emitted_bytes() {
    let fixture = Fixture::new("cursor-direct", "targets: {supported: [cursor]}\n");
    for (globs, expected) in [
        (
            "\"src/**/*.rs\"",
            "---\ndescription: Reviews.\nglobs: src/**/*.rs\nalwaysApply: false\n---\n\nReview.\n",
        ),
        (
            "[\"src/**/*.rs\", \"tests/**\"]",
            "---\ndescription: Reviews.\nglobs:\n- src/**/*.rs\n- tests/**\nalwaysApply: false\n---\n\nReview.\n",
        ),
    ] {
        fixture.source(
            SKILL,
            "Reviews.",
            &format!("targets:\n  cursor: {{globs: {globs}, always_apply: false}}\n"),
            "Review.",
        );
        fixture.build("dist").assert().success();
        assert_eq!(fixture.read("dist/cursor/rules/review.mdc"), expected);
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        assert!(!lint.stderr.contains("WLC016"), "{}", lint.stderr);
    }
}
