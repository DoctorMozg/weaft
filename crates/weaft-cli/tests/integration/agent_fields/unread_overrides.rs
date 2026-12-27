use super::field_lint_support::{
    assert_one_finding, context, findings, help_for, naming, plugin_fixture,
};

use super::*;

const MANIFEST: &str = "targets: {supported: [claude-code, codex]}\nparameters:\n  fast: {type: bool, default: false}\n  live: {type: bool, default: true}\n";

fn reviewer_context(host: &str) -> String {
    context("reviewer", host, AGENT)
}

#[test]
fn unread_keys_are_reported_at_direct_active_and_inactive_positions() {
    let fixture = Fixture::new("unread-positions", MANIFEST);
    fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    t3_tools: [Read]\n    when:\n      fast: {colr: red}\n      live: {t3_tools: [Grep]}\n  codex:\n    max_turns: 3\n    when:\n      fast: {memory: project}\n      live: {color: blue}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    for (rule, path, host) in [
        ("WLC005", "targets.claude-code.t3_tools", "claude-code"),
        (
            "WLC005",
            "targets.claude-code.when.fast.colr",
            "claude-code",
        ),
        (
            "WLC005",
            "targets.claude-code.when.live.t3_tools",
            "claude-code",
        ),
        ("WLC003", "targets.codex.max_turns", "codex"),
        ("WLC003", "targets.codex.when.fast.memory", "codex"),
        ("WLC003", "targets.codex.when.live.color", "codex"),
    ] {
        assert_one_finding(
            &lint.stderr,
            &format!("warning[{rule} "),
            path,
            Some(&reviewer_context(host)),
        );
    }
    for reserved in [
        "targets.claude-code.when",
        "targets.claude-code.when.fast",
        "targets.codex.when",
        "targets.codex.when.live",
    ] {
        assert!(
            naming(&lint.stderr, reserved).is_empty(),
            "{reserved}: {}",
            lint.stderr
        );
    }
}

#[test]
fn invalid_typed_value_keeps_independent_unread_override_findings() {
    let fixture = Fixture::new("unread-invalid-value", MANIFEST);
    let context = reviewer_context("claude-code");
    let invalid_path = "targets.claude-code.when.fast.omit_claude_md";
    let mut advisories = Vec::new();
    for (value, exit) in [("false", 0), (r#""false""#, 1)] {
        fixture.agent(
                "reviewer",
                &format!(
                    "targets:\n  claude-code:\n    maxTurns: 8\n    main_agent: false\n    when:\n      fast: {{omit_claude_md: {value}, typo: null}}\n"
                ),
            );
        let lint = run(fixture.cmd("lint"));
        assert_eq!(lint.code, Some(exit), "{}", lint.stderr);
        if exit == 1 {
            assert_one_finding(&lint.stderr, "error[WLC016 ", invalid_path, Some(&context));
        } else {
            assert!(
                naming(&lint.stderr, invalid_path).is_empty(),
                "{}",
                lint.stderr
            );
        }
        for (prefix, path) in [
            ("warning[WLC005 ", "targets.claude-code.maxTurns"),
            ("warning[WLC003 ", "targets.claude-code.main_agent"),
            ("warning[WLC005 ", "targets.claude-code.when.fast.typo"),
        ] {
            assert_one_finding(&lint.stderr, prefix, path, Some(&context));
        }
        advisories.push(
            ["WLC003", "WLC005"]
                .into_iter()
                .flat_map(|rule| findings(&lint.stderr, rule))
                .filter(|line| line.contains("targets.claude-code."))
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(advisories[0], advisories[1]);
}

#[test]
fn malformed_when_keeps_direct_unread_siblings() {
    let fixture = Fixture::new("unread-invalid-structure", MANIFEST);
    fixture.agent(
        "reviewer",
        "targets:\n  claude-code: {typo: false, when: null}\n",
    );
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    assert_one_finding(
        &lint.stderr,
        "error[WLC016 ",
        "targets.claude-code.when",
        Some(&reviewer_context("claude-code")),
    );
    assert_one_finding(
        &lint.stderr,
        "warning[WLC005 ",
        "targets.claude-code.typo",
        Some(&reviewer_context("claude-code")),
    );
}

const MALFORMED_SIBLINGS: &str = "  claude-code:
    maxTurns: 8
    main_agent: false
    1: false
    when:
      fast: {omit_claude_md: 'false', inactive_typo: null}
      live: {true: false, numeric_typo: no}
      nested: {when: {}, nested_typo: no}
      bad: false
      text: {text_typo: no}
      missing: {missing_typo: no}
      true: {selector_typo: no}
  codex: false
";

#[test]
fn rejected_branches_keep_independent_direct_and_inactive_unread_leaves() {
    let fixture = Fixture::new(
        "unread-sibling-branches",
        &format!(
            "{}  nested: {{type: bool, default: false}}\n  bad: {{type: bool, default: false}}\n  text: {{type: string, default: value}}\n",
            MANIFEST.replace("claude-code, codex", "claude-code, codex, cursor")
        ),
    );
    for (host, exit) in [("claude-code", 1), ("codex", 1), ("cursor", 0)] {
        fixture.agent(
            "reviewer",
            &format!("targets:\n  supported: [{host}]\n{MALFORMED_SIBLINGS}"),
        );
        let lint = run(fixture.cmd("lint"));
        assert_eq!(lint.code, Some(exit), "{}", lint.stderr);
        for (rule, path) in [
            ("WLC005", "targets.claude-code.maxTurns"),
            ("WLC003", "targets.claude-code.main_agent"),
            ("WLC005", "targets.claude-code.when.fast.inactive_typo"),
        ] {
            assert_one_finding(
                &lint.stderr,
                &format!("warning[{rule} "),
                path,
                Some(&reviewer_context("claude-code")),
            );
        }
        assert!(help_for(&lint.stderr, "targets.claude-code.maxTurns").contains("max_turns"));
        for key in [
            "numeric_typo",
            "nested_typo",
            "text_typo",
            "missing_typo",
            "selector_typo",
        ] {
            assert!(!lint.stderr.contains(key), "{}", lint.stderr);
        }
        let errors = findings(&lint.stderr, "WLC016");
        assert_eq!(
            errors.len(),
            match host {
                "claude-code" => 8,
                "codex" => 1,
                _ => 0,
            },
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .all(|line| line.contains(&reviewer_context(host))),
            "{errors:?}"
        );
    }
}

#[test]
fn merged_instructions_and_dropped_commands_report_authored_overrides() {
    let fixture = Fixture::new(
        "unread-fieldless-kinds",
        "targets: {supported: [antigravity, codex]}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    let sources = [
        ("antigravity", "guidance", "instructions/guidance.md"),
        ("codex", "action", "commands/action.md"),
    ];
    for (host, _, source) in sources {
        fixture.source(
                source,
                "Fixture.",
                &format!(
                    "top_typo: true\ntargets:\n  supported: [{host}]\n  {host}:\n    direct_typo: false\n    when:\n      fast: {{inactive_typo: null}}\n"
                ),
                "Fixture.",
            );
    }
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    assert!(
        findings(&lint.stderr, "WLC001")
            .iter()
            .any(|line| line.contains("action") && line.contains("codex")),
        "{}",
        lint.stderr
    );
    assert!(
        naming(&lint.stderr, "top_typo").len() == 1
            && naming(&lint.stderr, "top_typo")[0].contains("action"),
        "{}",
        lint.stderr
    );
    assert_eq!(findings(&lint.stderr, "WLC005").len(), 5, "{}", lint.stderr);
    for (host, name, source) in sources {
        let attribution = context(name, host, source);
        for leaf in ["direct_typo", "when.fast.inactive_typo"] {
            assert_one_finding(
                &lint.stderr,
                "warning[WLC005 ",
                &format!("targets.{host}.{leaf}"),
                Some(&attribution),
            );
        }
    }
}

#[test]
fn false_null_and_empty_override_values_are_reported() {
    let fixture = Fixture::new("unread-inert", MANIFEST);
    fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    omit_claude_md: false\n    memory: null\n    color: \"\"\n    when:\n      fast: {memory: null, isolation: []}\n  claude-code: {t3_tools: []}\n",
        );
    fixture.source(
        SKILL,
        "Reviews.",
        "targets:\n  codex: {user_invocable: false}\n",
        "Review.",
    );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    for (rule, path, host) in [
        ("WLC003", "targets.codex.omit_claude_md", "codex"),
        ("WLC003", "targets.codex.memory", "codex"),
        ("WLC003", "targets.codex.color", "codex"),
        ("WLC003", "targets.codex.when.fast.memory", "codex"),
        ("WLC003", "targets.codex.when.fast.isolation", "codex"),
        ("WLC005", "targets.claude-code.t3_tools", "claude-code"),
    ] {
        assert_one_finding(
            &lint.stderr,
            &format!("warning[{rule} "),
            path,
            Some(&reviewer_context(host)),
        );
    }
    assert_one_finding(
        &lint.stderr,
        "warning[WLC003 ",
        "targets.codex.user_invocable",
        Some(&context("review", "codex", SKILL)),
    );
}

#[test]
fn read_and_intentionally_omitted_override_keys_stay_silent() {
    let fixture = Fixture::new("unread-silent", MANIFEST);
    fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    max_turns: 8\n    tools: [Read]\n    when:\n      fast: {color: red, effort: low}\n  codex:\n    model: gpt-6.2-sol\n    is_background: true\n    when:\n      live: {model_reasoning_effort: low}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    assert!(!lint.stderr.contains("targets."), "{}", lint.stderr);
    assert!(!lint.stderr.contains("WLC003"), "{}", lint.stderr);
    assert!(!lint.stderr.contains("WLC005"), "{}", lint.stderr);
}

#[test]
fn a_block_for_a_host_outside_the_project_is_checked_against_that_host() {
    let fixture = Fixture::new(
        "unread-unselected",
        "targets: {supported: [claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    max_turns: 3\n    t3_tools: [Read]\n    model: gpt-6.2-sol\n    when:\n      fast: {color: red}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    for (rule, path) in [
        ("WLC003", "targets.codex.max_turns"),
        ("WLC005", "targets.codex.t3_tools"),
        ("WLC003", "targets.codex.when.fast.color"),
    ] {
        assert_one_finding(
            &lint.stderr,
            &format!("warning[{rule} "),
            path,
            Some(&reviewer_context("codex")),
        );
    }
    assert!(
        naming(&lint.stderr, "targets.codex.model").is_empty(),
        "{}",
        lint.stderr
    );
}

#[test]
fn a_dropped_placement_reads_no_override_key() {
    let fixture = Fixture::new("unread-drop", "targets: {supported: [agents-md, codex]}\n");
    fixture.agent(
            "reviewer",
            "targets:\n  agents-md: {model: gpt-6.2-sol, description: Other., t3_tools: [Read]}\n  codex: {model: gpt-6.2-sol, description: Other.}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    for (rule, path) in [
        ("WLC003", "targets.agents-md.model"),
        ("WLC003", "targets.agents-md.description"),
        ("WLC005", "targets.agents-md.t3_tools"),
    ] {
        assert_one_finding(
            &lint.stderr,
            &format!("warning[{rule} "),
            path,
            Some(&reviewer_context("agents-md")),
        );
    }
    for read in ["targets.codex.model", "targets.codex.description"] {
        assert!(
            naming(&lint.stderr, read).is_empty(),
            "{read}: {}",
            lint.stderr
        );
    }
    assert!(
        findings(&lint.stderr, "WLC001")
            .iter()
            .any(|line| line.contains("reviewer") && line.contains("agents-md")),
        "{}",
        lint.stderr
    );
}

#[test]
fn native_cased_claude_keys_are_unknown_with_migration_help() {
    let fixture = Fixture::new("unread-native", MANIFEST);
    fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    maxTurns: 8\n    omitClaudeMd: true\n    when:\n      fast: {colr: red}\n",
        );
    fixture.source(
        SKILL,
        "Reviews.",
        "targets:\n  claude-code: {argument-hint: \"[x]\", user-invocable: false}\n",
        "Review.",
    );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    for (artifact, source, key, canonical) in [
        ("reviewer", AGENT, "maxTurns", "max_turns"),
        ("reviewer", AGENT, "omitClaudeMd", "omit_claude_md"),
        ("review", SKILL, "argument-hint", "argument_hint"),
        ("review", SKILL, "user-invocable", "user_invocable"),
    ] {
        let path = format!("targets.claude-code.{key}");
        let expected_context = context(artifact, "claude-code", source);
        if key == "user-invocable" {
            let unknown: Vec<_> = findings(&lint.stderr, "WLC005")
                .into_iter()
                .filter(|line| line.contains(&path) && line.contains(&expected_context))
                .collect();
            assert_eq!(unknown.len(), 1, "{path}: {}", lint.stderr);
            let guard_losses: Vec<_> = findings(&lint.stderr, "WLC019")
                .into_iter()
                .filter(|line| line.contains(&path))
                .collect();
            assert_eq!(guard_losses.len(), 2, "{path}: {}", lint.stderr);
        } else {
            assert_one_finding(
                &lint.stderr,
                "warning[WLC005 ",
                &path,
                Some(&expected_context),
            );
        }
        let migration = format!("`claude-code` reads `{canonical}` and emits it as `{key}`");
        let help = help_for(&lint.stderr, &path);
        assert!(help.contains(&migration), "{path}: {help}");
    }
    let typo = help_for(&lint.stderr, "targets.claude-code.when.fast.colr");
    assert!(typo.contains("`color`"), "{typo}");
}

#[test]
fn top_level_allowed_tools_keeps_its_prior_finding() {
    let fixture = Fixture::new(
        "unread-top-level-allowed",
        "targets: {supported: [claude-code]}\n",
    );
    fixture.source(SKILL, "Reviews.", "allowed_tools: [Read]\n", "Review.");
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    let lines = findings(&lint.stderr, "WLC003");
    assert_eq!(lines.len(), 1, "{}", lint.stderr);
    assert!(
        lines[0].starts_with(
            "warning[WLC003 field-not-represented]: weaft does not emit the authored \
                 `allowed_tools` field for `claude-code` (review"
        ),
        "{}",
        lint.stderr
    );
    assert!(
        findings(&lint.stderr, "WLC005").is_empty(),
        "{}",
        lint.stderr
    );
}

#[test]
fn top_level_claude_only_keys_stay_unknown_fields() {
    let fixture = Fixture::new(
        "unread-top-level-unknown",
        "targets: {supported: [claude-code]}\n",
    );
    fixture.source(
        SKILL,
        "Reviews.",
        "argument_hint: \"[x]\"\nuser_invocable: false\n",
        "Review.",
    );
    fixture.agent("reviewer", "max_turns: 3\nomit_claude_md: false\n");
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    let unknown = findings(&lint.stderr, "WLC005");
    // `user_invocable` is a guard Claude output reads at the top level (ADR-0049).
    for (key, reports) in [
        ("argument_hint", 1),
        ("user_invocable", 0),
        ("max_turns", 1),
        ("omit_claude_md", 1),
    ] {
        let field = format!("unknown field `{key}`");
        assert_eq!(
            unknown.iter().filter(|line| line.contains(&field)).count(),
            reports,
            "{key}: {}",
            lint.stderr
        );
        assert!(
            findings(&lint.stderr, "WLC003")
                .iter()
                .all(|line| !line.contains(&format!("`{key}`"))),
            "{key}: {}",
            lint.stderr
        );
    }
}

#[test]
fn a_top_level_effort_is_known_and_unrepresented_off_claude() {
    let fixture = Fixture::new(
        "unread-top-level-effort",
        "targets: {supported: [claude-code, codex]}\n",
    );
    fixture.agent("reviewer", "effort: high\n");
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    let effort: Vec<&str> = findings(&lint.stderr, "WLC003")
        .into_iter()
        .filter(|line| line.contains("`effort`"))
        .collect();
    assert_eq!(effort.len(), 1, "{}", lint.stderr);
    assert!(effort[0].contains("`codex`"), "{}", lint.stderr);
    assert!(
        !lint.stderr.contains("unknown field `effort`"),
        "{}",
        lint.stderr
    );
}

#[test]
fn rule_levels_and_allowances_apply_to_each_override_rule_separately() {
    let known = "targets.codex.max_turns";
    let unknown = "targets.claude-code.t3_tools";
    for (tag, lint_config, success, kept, gone) in [
        (
            "levels-known-error",
            "lint: {rules: {WLC003: error, WLC005: off}}\n",
            false,
            ("error[WLC003 ", known),
            unknown,
        ),
        (
            "levels-unknown-error",
            "lint: {rules: {WLC003: off, WLC005: error}}\n",
            false,
            ("error[WLC005 ", unknown),
            known,
        ),
        (
            "allow-unknown",
            "lint: {allow: {WLC005: [reviewer]}}\n",
            true,
            ("warning[WLC003 ", known),
            unknown,
        ),
        (
            "allow-known",
            "lint: {allow: {WLC003: [reviewer]}}\n",
            true,
            ("warning[WLC005 ", unknown),
            known,
        ),
    ] {
        let fixture = Fixture::new(
            &format!("unread-{tag}"),
            &format!("{MANIFEST}{lint_config}"),
        );
        fixture.agent(
            "reviewer",
            "targets:\n  codex: {max_turns: 3}\n  claude-code: {t3_tools: [Read]}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert_eq!(lint.success, success, "{tag}: {}", lint.stderr);
        let (prefix, path) = kept;
        let host = if path == known {
            "codex"
        } else {
            "claude-code"
        };
        assert_one_finding(&lint.stderr, prefix, path, Some(&reviewer_context(host)));
        assert!(
            naming(&lint.stderr, gone).is_empty(),
            "{tag}: {}",
            lint.stderr
        );
    }
}

#[test]
fn unread_override_findings_carry_their_plugin_and_source() {
    let fixture = plugin_fixture("unread-plugin", "claude-code, codex", "");
    let source = "plugins/demo/agents/reviewer.md";
    fixture.source(
        source,
        "Reviews files.",
        "targets:\n  codex: {max_turns: 3}\n",
        "Review.",
    );
    let lint = run(fixture.cmd("lint"));
    assert_one_finding(
        &lint.stderr,
        "warning[WLC003 field-not-represented]: [demo] ",
        "targets.codex.max_turns",
        Some(&context("reviewer", "codex", source)),
    );
}

/// A literal key `"when.fast.max_turns"` is its own leaf: it displays quoted and never merges
/// with the nested `when.fast.max_turns` path.
#[test]
fn a_literal_dotted_key_and_the_nested_path_are_separate_findings() {
    let fixture = Fixture::new("unread-dotted", MANIFEST);
    fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    \"when.fast.max_turns\": 3\n    when:\n      fast: {max_turns: 4}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    let codex = reviewer_context("codex");
    assert_one_finding(
        &lint.stderr,
        "warning[WLC003 ",
        "targets.codex.when.fast.max_turns",
        Some(&codex),
    );
    // The whole literal key is not a known field, so it is an unknown-field finding.
    assert_one_finding(
        &lint.stderr,
        "warning[WLC005 ",
        "targets.codex.\"when.fast.max_turns\"",
        Some(&codex),
    );
}

#[cfg(target_os = "linux")]
#[test]
fn an_unread_override_advisory_identifies_a_non_utf8_source() {
    use super::field_lint_support::non_utf8_source;

    let fixture = Fixture::new("unread-non-utf8", MANIFEST);
    fixture.agent("reviewer", "targets:\n  codex: {max_turns: 3}\n");
    let display = non_utf8_source(&fixture, AGENT);
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    assert_one_finding(
        &lint.stderr,
        "warning[WLC003 ",
        "targets.codex.max_turns",
        Some(&display),
    );
}
