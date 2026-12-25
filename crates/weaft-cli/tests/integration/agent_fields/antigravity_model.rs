use super::*;

const MANIFEST: &str =
    "targets: {supported: [antigravity]}\nparameters:\n  fast: {type: bool, default: false}\n";

fn emitted(fixture: &Fixture, out: &str, name: &str) -> String {
    fixture.read(&format!("{out}/antigravity/.agents/agents/{name}.md"))
}

#[test]
fn canonical_aliases_map_to_antigravity_models() {
    let fixture = Fixture::new("antigravity-aliases", MANIFEST);
    let cases = [
        ("opus-role", "model: opus\n", Some("pro")),
        ("fable-role", "model: fable\n", Some("pro")),
        ("sonnet-role", "model: sonnet\n", Some("inherit")),
        ("haiku-role", "model: haiku\n", Some("flash")),
        ("inherit-role", "model: inherit\n", Some("inherit")),
        ("absent-role", "", None),
        ("null-role", "model: null\n", None),
    ];
    for (name, model, _) in cases {
        fixture.agent(name, model);
    }
    let build = run(fixture.build("dist"));
    assert!(build.success, "{}", build.stderr);
    assert!(!build.stderr.contains("WLC017"), "{}", build.stderr);
    for (name, _, expected) in cases {
        let agent = emitted(&fixture, "dist", name);
        assert_eq!(field(&agent, "model"), expected, "{name}: {agent}");
    }
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    assert!(!lint.stderr.contains("WLC017"), "{}", lint.stderr);
    assert!(
        !lint
            .stderr
            .contains("weaft does not emit the authored `model` field for `antigravity`"),
        "{}",
        lint.stderr
    );
}

#[test]
fn the_alias_table_is_case_sensitive_and_closed() {
    for (value, expected) in [
        (None, "absent"),
        (Some("Opus"), "rejected:Opus"),
        (Some(""), "rejected:"),
        (Some("claude-opus-4-1"), "rejected:claude-opus-4-1"),
    ] {
        assert_eq!(
            subagent_lookup("antigravity", "model", value),
            expected,
            "{value:?}"
        );
    }
}

#[test]
fn the_alias_table_is_dated_and_lists_the_canonical_mappings() {
    let found = subagent_tables("antigravity", "model");
    assert!(!found.is_empty(), "no Antigravity subagent model table");
    for table in &found {
        assert_dated(table);
    }
    let entries: BTreeSet<(&str, &str)> = found
        .iter()
        .flat_map(|table| table.entries.iter().copied())
        .collect();
    for pair in [
        ("opus", "pro"),
        ("fable", "pro"),
        ("sonnet", "inherit"),
        ("haiku", "flash"),
        ("inherit", "inherit"),
    ] {
        assert!(entries.contains(&pair), "{pair:?}: {entries:?}");
    }
}

#[test]
fn an_explicit_native_override_wins_over_the_alias() {
    let fixture = Fixture::new("antigravity-native", MANIFEST);
    fixture.agent(
        "reviewer",
        "model: opus\ntargets:\n  antigravity: {model: flash}\n",
    );
    fixture.agent(
        "switch",
        "model: haiku\ntargets:\n  antigravity:\n    when:\n      fast: {model: pro}\n",
    );
    fixture.agent(
        "inheriting",
        "model: opus\ntargets:\n  antigravity: {model: inherit}\n",
    );
    fixture.build("base").assert().success();
    fixture
        .build("fast")
        .args(["--param", "fast=true"])
        .assert()
        .success();
    assert_eq!(
        field(&emitted(&fixture, "base", "reviewer"), "model"),
        Some("flash")
    );
    assert_eq!(
        field(&emitted(&fixture, "base", "switch"), "model"),
        Some("flash")
    );
    assert_eq!(
        field(&emitted(&fixture, "fast", "switch"), "model"),
        Some("pro")
    );
    assert_eq!(
        field(&emitted(&fixture, "base", "inheriting"), "model"),
        Some("inherit")
    );
}

#[test]
fn an_invalid_native_override_omits_the_field_without_the_alias_fallback() {
    let fixture = Fixture::new("antigravity-invalid-native", MANIFEST);
    fixture.agent(
        "reviewer",
        "model: opus\ntargets:\n  antigravity: {model: gemini}\n",
    );
    let build = run(fixture.build("dist"));
    assert!(build.success, "{}", build.stderr);
    let agent = emitted(&fixture, "dist", "reviewer");
    assert_eq!(field(&agent, "model"), None, "{agent}");
    assert!(agent.contains("Review files."), "{agent}");
    for output in [&build.stderr, &run(fixture.cmd("lint")).stderr] {
        let findings = lines_with(output, "WLC017");
        assert_eq!(findings.len(), 1, "{output}");
        assert!(findings[0].starts_with("warning["), "{output}");
        for part in [
            "targets.antigravity.model",
            "`gemini`",
            "reviewer",
            "antigravity",
        ] {
            assert!(findings[0].contains(part), "{part}: {output}");
        }
        for fallback in ["`opus`", "`pro`"] {
            assert!(!findings[0].contains(fallback), "{fallback}: {output}");
        }
        let message = "warning[WLC017 model-value-unmapped]: `targets.antigravity.model` \
                           rejected value `gemini`: `antigravity` omits the `model` field (";
        assert!(findings[0].starts_with(message), "{output}");
    }
}

#[test]
fn an_invalid_canonical_model_is_reported_and_omitted() {
    let fixture = Fixture::new("antigravity-invalid-alias", MANIFEST);
    fixture.agent("wrong-case", "model: Opus\n");
    fixture.agent("vendor-id", "model: claude-opus-4-1\n");
    let build = run(fixture.build("dist"));
    assert!(build.success, "{}", build.stderr);
    let findings = lines_with(&build.stderr, "WLC017");
    assert_eq!(findings.len(), 2, "{}", build.stderr);
    for (name, value) in [("wrong-case", "`Opus`"), ("vendor-id", "`claude-opus-4-1`")] {
        assert!(
            findings
                .iter()
                .any(|line| line.contains(name) && line.contains(value)),
            "{name}: {}",
            build.stderr
        );
        assert_eq!(field(&emitted(&fixture, "dist", name), "model"), None);
    }
}

#[test]
fn a_valid_native_override_shadows_an_invalid_alias() {
    let fixture = Fixture::new("antigravity-shadow", MANIFEST);
    fixture.agent(
        "reviewer",
        "model: Opus\ntargets:\n  antigravity: {model: flash}\n",
    );
    let build = run(fixture.build("dist"));
    assert!(build.success, "{}", build.stderr);
    assert_eq!(
        field(&emitted(&fixture, "dist", "reviewer"), "model"),
        Some("flash")
    );
    assert!(!build.stderr.contains("WLC017"), "{}", build.stderr);
    let lint = run(fixture.cmd("lint"));
    assert!(!lint.stderr.contains("WLC017"), "{}", lint.stderr);
}

/// Rewrite the reviewer with one `targets.antigravity` block and load the project.
fn guarded_project(fixture: &Fixture, overrides: &str) -> Project {
    fixture.agent(
        "reviewer",
        &format!("targets:\n  antigravity: {overrides}\n"),
    );
    fixture.load()
}

#[test]
fn the_restriction_guard_admits_description_and_model_metadata() {
    let fixture = Fixture::new("antigravity-guard", MANIFEST);
    let target = target_by_id("antigravity").unwrap();
    for accepted in [
        "{description: Antigravity reviewer., model: flash}",
        "{when: {fast: {description: Fast reviewer., model: pro}}}",
    ] {
        let project = guarded_project(&fixture, accepted);
        let view = view(select_flat(&project, "reviewer", "antigravity", &[]));
        assert!(
            target
                .validate_artifact(artifact(&project, "reviewer"), &view)
                .is_ok(),
            "{accepted}"
        );
        fixture.build("dist").assert().success();
    }
}

#[test]
fn the_restriction_guard_keeps_other_keys_closed_next_to_metadata() {
    let fixture = Fixture::new("antigravity-guard-closed", MANIFEST);
    let target = target_by_id("antigravity").unwrap();
    // Accepted metadata next to a closed key does not open the block.
    for rejected in [
        "{permissions: {read: deny}}",
        "{color: red}",
        "{when: {fast: {permissions: {read: deny}}}}",
        "{when: {fast: {color: red}}}",
        "{description: Antigravity reviewer., color: red}",
        "{model: flash, permissions: {read: deny}}",
        "{when: {fast: {description: Fast reviewer., permissions: {read: deny}}}}",
        "{description: Antigravity reviewer., when: {fast: {model: pro, color: red}}}",
    ] {
        let project = guarded_project(&fixture, rejected);
        match select_flat(&project, "reviewer", "antigravity", &[]) {
            Ok(view) => assert!(
                target
                    .validate_artifact(artifact(&project, "reviewer"), &view)
                    .is_err(),
                "{rejected}"
            ),
            Err(errors) => {
                assert_conditional_error(&errors, "targets.antigravity", "antigravity", "reviewer");
            },
        }
        for command in ["build", "preview", "lint"] {
            let result = run(fixture.cmd(command));
            assert_eq!(
                result.code,
                Some(1),
                "{command} {rejected}: {}",
                result.stderr
            );
            let stderr = result.stderr.replace('\\', "/");
            assert!(
                stderr.contains("error[WLC018 antigravity-restriction]: `antigravity` cannot represent the authored `targets.antigravity.")
                    && stderr.contains("(reviewer → antigravity, agents/reviewer.md)"),
                "{command} {rejected}: {stderr}"
            );
        }
    }
}
