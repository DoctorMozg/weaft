use super::field_lint_support::{assert_one_finding, context, findings, naming};

use super::*;

const MANIFEST: &str = "targets: {supported: [antigravity, claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n";

#[test]
fn conditional_restrictions_are_checked_with_empty_or_foreign_views() {
    let fixture = flat_fixture("guard-raw-branch", "antigravity, codex");
    fixture.agent("reviewer", "targets:\n  antigravity:\n    when:\n      fast: {tools: [Read], inheritMcp: false}\n  codex: {model: gpt-6.2-sol}\n");
    let project = fixture.load();
    let agent = artifact(&project, "reviewer");
    let target = target_by_id("antigravity").unwrap();
    let foreign = view(select_flat(&project, "reviewer", "codex", &[]));
    let inactive = view(select_flat(&project, "reviewer", "antigravity", &[]));
    let active = view(select_flat(
        &project,
        "reviewer",
        "antigravity",
        &[("fast", "true")],
    ));
    for overrides in [OverrideView::empty(), foreign, inactive, active] {
        let findings = target.preflight(agent, &overrides);
        assert_eq!(findings.len(), 2, "{findings:?}");
        for key in ["tools", "inheritMcp"] {
            assert!(
                findings.iter().any(|finding| {
                    finding.rule() == &rules::WLC018
                        && finding
                            .message
                            .contains(&format!("targets.antigravity.when.fast.{key}"))
                }),
                "{findings:?}"
            );
        }
        let error = target
            .validate_artifact(agent, &overrides)
            .expect_err("closed keys must be rejected");
        assert!(
            error.to_string().contains("targets.antigravity.when.fast"),
            "{error}"
        );
    }
}

/// The only finding naming `path` is the mandatory WLC018 error for the reviewer agent.
fn assert_guard_error(stderr: &str, path: &str) {
    assert_one_finding(
        stderr,
        "error[WLC018 ",
        path,
        Some(&context("reviewer", "antigravity", AGENT)),
    );
}

/// Finding lines naming `path` with one artifact's attribution.
fn naming_for<'a>(stderr: &'a str, path: &str, context: &str) -> Vec<&'a str> {
    naming(stderr, path)
        .into_iter()
        .filter(|line| line.contains(context))
        .collect()
}

#[test]
fn the_antigravity_guard_ignores_configuration_of_its_own_rule() {
    for (tag, lint_config) in [
        ("wlc018-off", "lint: {rules: {WLC018: off}}\n"),
        ("wlc018-warn", "lint: {rules: {WLC018: warn}}\n"),
        ("wlc018-allow", "lint: {allow: {WLC018: [reviewer]}}\n"),
        (
            "wlc018-allow-kind",
            "lint: {allow: {WLC018: [subagent:reviewer]}}\n",
        ),
    ] {
        let fixture = Fixture::new(
            &format!("guard-mandatory-{tag}"),
            &format!("{MANIFEST}{lint_config}"),
        );
        fixture.agent("reviewer", "targets:\n  antigravity: {tools: [Read]}\n");
        let lint = run(fixture.cmd("lint"));
        assert_eq!(lint.code, Some(1), "{tag}: {}", lint.stderr);
        assert_guard_error(&lint.stderr, "targets.antigravity.tools");
    }
}

/// `restriction_cases` in `host_targets_cli` covers the `snake_case` keys; this covers the
/// camelCase inherit spellings in an inactive branch, each at its exact leaf.
#[test]
fn inactive_camel_cased_inherit_keys_are_rejected_at_their_exact_path() {
    let fixture = Fixture::new("guard-inactive-camel", MANIFEST);
    fixture.agent(
            "reviewer",
            "targets:\n  antigravity:\n    when:\n      fast: {inheritMcp: false, inheritCustomizations: false}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    for key in ["inheritMcp", "inheritCustomizations"] {
        assert_guard_error(
            &lint.stderr,
            &format!("targets.antigravity.when.fast.{key}"),
        );
    }
}

#[test]
fn a_guard_error_suppresses_only_the_advisory_for_its_own_leaf() {
    let fixture = Fixture::new(
        "guard-dedup",
        "targets: {supported: [antigravity, codex]}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    fixture.agent(
            "reviewer",
            "is_background: true\ntargets:\n  antigravity: {tools: [Read], max_turns: 3, t3_tools: [Read]}\n  codex: {tools: [Read]}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    // Every non-admitted key is its own WLC018 error, which replaces that leaf's advisory.
    for leaf in ["tools", "max_turns", "t3_tools"] {
        assert_guard_error(&lint.stderr, &format!("targets.antigravity.{leaf}"));
    }
    assert_one_finding(
        &lint.stderr,
        "warning[WLC003 ",
        "targets.codex.tools",
        Some(&context("reviewer", "codex", AGENT)),
    );
    assert!(
        findings(&lint.stderr, "WLC003")
            .iter()
            .any(|line| line.starts_with("warning[")
                && line.contains("`is_background` field for `antigravity`")),
        "{}",
        lint.stderr
    );
}

/// Dedup keys on the source identity: the same leaf in a same-named skill keeps its advisory.
#[test]
fn a_guard_error_leaves_the_same_leaf_of_another_artifact_its_advisory() {
    let fixture = Fixture::new("guard-identity", MANIFEST);
    let fields = "targets:\n  antigravity: {max_turns: 3}\n";
    fixture.agent("reviewer", fields);
    let skill = "skills/reviewer/SKILL.md";
    fixture.source(skill, "Reviews.", fields, "Review.");
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    let path = "targets.antigravity.max_turns";
    let agent = naming_for(
        &lint.stderr,
        path,
        &context("reviewer", "antigravity", AGENT),
    );
    assert!(
        agent.len() == 1 && agent[0].starts_with("error[WLC018 "),
        "{}",
        lint.stderr
    );
    let skill = naming_for(
        &lint.stderr,
        path,
        &context("reviewer", "antigravity", skill),
    );
    assert!(
        skill.len() == 1 && skill[0].starts_with("warning["),
        "{}",
        lint.stderr
    );
    assert_eq!(naming(&lint.stderr, path).len(), 2, "{}", lint.stderr);
}

#[test]
fn a_nested_leaf_error_leaves_a_literal_dotted_key_its_own_error() {
    let fixture = Fixture::new("guard-dotted", MANIFEST);
    fixture.agent(
            "reviewer",
            "targets:\n  antigravity:\n    \"when.fast.tools\": [Read]\n    when:\n      fast: {tools: [Read]}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    assert_guard_error(&lint.stderr, "targets.antigravity.when.fast.tools");
    assert_guard_error(&lint.stderr, "targets.antigravity.\"when.fast.tools\"");
}

/// Dedup also covers a top-level leaf: the error for `tools` replaces its WLC003 advisory.
#[test]
fn a_top_level_restriction_error_replaces_the_advisory_for_the_same_leaf() {
    let fixture = Fixture::new(
        "guard-top-level-dedup",
        "targets: {supported: [antigravity]}\n",
    );
    fixture.agent("reviewer", "tools: [Read]\n");
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    let errors: Vec<&str> = findings(&lint.stderr, "WLC018")
        .into_iter()
        .filter(|line| {
            line.starts_with("error[")
                && line.contains("`tools`")
                && line.contains(&context("reviewer", "antigravity", AGENT))
        })
        .collect();
    assert_eq!(errors.len(), 1, "{}", lint.stderr);
    let advisories: Vec<&str> = findings(&lint.stderr, "WLC003")
        .into_iter()
        .filter(|line| {
            line.contains("`tools`") && line.contains("`antigravity`") && line.contains("(reviewer")
        })
        .collect();
    assert!(advisories.is_empty(), "{}", lint.stderr);
}

#[cfg(target_os = "linux")]
#[test]
fn a_guard_error_identifies_a_non_utf8_source() {
    use super::field_lint_support::non_utf8_source;

    let fixture = Fixture::new("guard-non-utf8", MANIFEST);
    fixture.agent("reviewer", "targets:\n  antigravity: {tools: [Read]}\n");
    let display = non_utf8_source(&fixture, AGENT);
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    assert_one_finding(
        &lint.stderr,
        "error[WLC018 ",
        "targets.antigravity.tools",
        Some(&display),
    );
}

const PI: &str = "targets: {supported: [pi], pi: {subagents: pi-subagents-0.90.0}}\nparameters:\n  fast: {type: bool, default: false}\n";

#[test]
fn pi_keeps_its_configurable_guard_error_for_an_inactive_override() {
    let fixture = Fixture::new("guard-pi", PI);
    fixture.agent(
        "reviewer",
        "targets:\n  pi:\n    when:\n      fast: {model: flash}\n",
    );
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    assert_one_finding(
        &lint.stderr,
        "error[WLC003 ",
        "targets.pi.when.fast.model",
        Some(&context("reviewer", "pi", AGENT)),
    );
    assert!(
        findings(&lint.stderr, "WLC018").is_empty(),
        "{}",
        lint.stderr
    );
}

/// At its default error level the Pi adapter replaces the WLC005 that the relaxed levels keep.
#[test]
fn pi_guard_error_at_its_default_level_replaces_the_advisory_for_its_leaf() {
    let fixture = Fixture::new("guard-pi-default", PI);
    fixture.agent(
        "reviewer",
        "targets:\n  pi:\n    when:\n      fast: {t3_tools: [Read]}\n",
    );
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    assert_one_finding(
        &lint.stderr,
        "error[WLC003 ",
        "targets.pi.when.fast.t3_tools",
        Some(&context("reviewer", "pi", AGENT)),
    );
}

#[test]
fn a_relaxed_pi_guard_leaves_independent_override_findings_in_place() {
    for level in ["warn", "off"] {
        let fixture = Fixture::new(
            &format!("guard-pi-{level}"),
            &format!("{PI}lint: {{rules: {{WLC003: {level}}}}}\n"),
        );
        fixture.agent(
            "reviewer",
            "targets:\n  pi:\n    when:\n      fast: {t3_tools: [Read]}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{level}: {}", lint.stderr);
        let path = "targets.pi.when.fast.t3_tools";
        assert!(
            naming(&lint.stderr, path).iter().any(|line| {
                line.starts_with("warning[WLC005 ")
                    && line.contains(&context("reviewer", "pi", AGENT))
            }),
            "{level}: {}",
            lint.stderr
        );
    }
}
