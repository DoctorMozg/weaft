use super::*;

const GHOST: &str = "targets:\n  codex:\n    when:\n      ghost: {description: Ghost.}\n";

/// Plugin `demo` carries a plain role; plugin `other` merged instructions with a WLC016 block.
fn excluded_contributor_fixture(tag: &str) -> Fixture {
    let fixture = Fixture::new(tag, COLLECTION);
    fixture.write("plugins/demo/plugin.yaml", PLUGIN);
    fixture.write("plugins/other/plugin.yaml", PLUGIN);
    fixture.source(
        "plugins/demo/agents/reviewer.md",
        "Reviews files.",
        "",
        "Review.",
    );
    fixture.source(
        "plugins/other/instructions/guide.md",
        "Guides.",
        GHOST,
        "MERGED-GUIDE",
    );
    fixture
}

fn assert_nested_condition_rejected(command: &str, failed: &Run) {
    assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
    let shape = shape_line(&failed.stderr, "when.fast.when", "codex");
    assert!(
        shape.starts_with("error[")
            && shape.contains("branches cannot nest")
            && shape.replace('\\', "/").contains(AGENT),
        "{command}: {}",
        failed.stderr
    );
    assert!(!failed.stdout.contains("NESTED-BODY"), "{command}");
    assert!(!failed.stdout.contains("reviewer (subagent)"), "{command}");
}

fn write_nested_condition(fixture: &Fixture, payload: &str) {
    fixture.source(
            AGENT,
            "Reviews files.",
            &format!(
                "targets:\n  codex:\n    model_reasoning_effort: ultra\n    when: {{fast: {{when: {{fast: {{{payload}}}}}}}}}\n"
            ),
            "NESTED-BODY",
        );
}

#[test]
fn an_invalid_condition_in_an_excluded_plugin_leaves_the_selected_plugin_alone() {
    let fixture = Fixture::new("excluded-sibling", COLLECTION);
    fixture.write("plugins/demo/plugin.yaml", PLUGIN);
    fixture.write("plugins/other/plugin.yaml", PLUGIN);
    fixture.source(
        "plugins/demo/agents/reviewer.md",
        "Reviews files.",
        "",
        "Review.",
    );
    fixture.source("plugins/other/agents/helper.md", "Helps.", GHOST, "Help.");

    for command in ["build", "preview", "lint"] {
        let selected = filtered(&fixture, command, "demo");
        assert!(selected.success, "{command}: {}", selected.stderr);
        assert!(
            !selected.stderr.contains("WLC016"),
            "{command}: {}",
            selected.stderr
        );

        let invalid = filtered(&fixture, command, "other");
        assert_eq!(invalid.code, Some(1), "{command}: {}", invalid.stderr);
        let findings = lines_with(&invalid.stderr, "WLC016");
        assert_eq!(findings.len(), 1, "{command}: {}", invalid.stderr);
        assert!(
            findings[0].contains("[other]")
                && findings[0].contains("targets.codex.when.ghost")
                && findings[0].contains("helper"),
            "{command}: {}",
            invalid.stderr
        );
    }
}

#[test]
fn an_invalid_block_for_a_host_outside_the_build_does_not_fail() {
    let fixture = Fixture::new(
        "unbuilt-host",
        "targets: {supported: [codex, claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    fixture.agent(
        "reviewer",
        "targets:\n  claude-code:\n    when:\n      ghost: {tools: [Read]}\n",
    );
    let codex = run({
        let mut command = fixture.build("codex-only");
        command.args(["--target", "codex"]);
        command
    });
    assert!(codex.success, "{}", codex.stderr);
    assert!(!codex.stderr.contains("WLC016"), "{}", codex.stderr);
    assert!(fixture.0.join("codex-only").join(CODEX_AGENT).exists());

    let claude = run({
        let mut command = fixture.build("claude-only");
        command.args(["--target", "claude-code"]);
        command
    });
    assert_eq!(claude.code, Some(1), "{}", claude.stderr);
    assert!(
        lines_with(&claude.stderr, "WLC016")
            .iter()
            .any(|line| line.contains("targets.claude-code.when.ghost")),
        "{}",
        claude.stderr
    );
}

/// `should_render` still renders merged instructions of an excluded plugin into `AGENTS.md`.
#[test]
fn an_invalid_merged_contributor_from_an_excluded_plugin_withholds_its_host() {
    let fixture = excluded_contributor_fixture("excluded-merged");

    let build = filtered(&fixture, "build", "demo");
    assert_eq!(build.code, Some(1), "{}", build.stderr);
    let findings = lines_with(&build.stderr, "WLC016");
    assert_eq!(findings.len(), 1, "{}", build.stderr);
    assert!(
        findings[0].contains("[other]")
            && findings[0].contains("targets.codex.when.ghost")
            && findings[0]
                .replace('\\', "/")
                .contains("plugins/other/instructions/guide.md"),
        "{}",
        build.stderr
    );
    assert!(!fixture.0.join("dist/codex").exists());
    assert!(
        fixture
            .read("dist/claude-code/CLAUDE.md")
            .contains("MERGED-GUIDE"),
        "the later clean host still merges the excluded contributor"
    );

    let lint = filtered(&fixture, "lint", "demo");
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    assert!(
        lines_with(&lint.stderr, "WLC016")
            .iter()
            .any(|line| line.contains("[other]")
                && line
                    .replace('\\', "/")
                    .contains("plugins/other/instructions/guide.md")),
        "{}",
        lint.stderr
    );
}

#[test]
fn same_named_override_errors_identify_each_source_file() {
    let fixture = Fixture::new("same-named-instructions", "targets: {supported: [codex]}\n");
    let sources = ["instructions/left.md", "instructions/right.md"];
    for source in sources {
        fixture.write(
            source,
            format!("---\nname: guide\ndescription: Guides.\n{GHOST}---\nGuide.\n"),
        );
    }

    for command in [
        fixture.build("dist"),
        fixture.cmd("preview"),
        fixture.cmd("lint"),
    ] {
        let result = run(command);
        assert_eq!(result.code, Some(1), "{}", result.stderr);
        let findings = lines_with(&result.stderr, "WLC016");
        assert_eq!(findings.len(), sources.len(), "{}", result.stderr);
        for source in sources {
            assert!(
                findings
                    .iter()
                    .any(|line| line.replace('\\', "/").contains(source)),
                "missing {source} in {}",
                result.stderr,
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn override_error_identifies_a_non_utf8_merged_source() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let fixture = excluded_contributor_fixture("non-utf8-merged");
    let guide = "plugins/other/instructions/guide.md";
    let native_name = OsStr::from_bytes(b"guide\xfe.md");
    fs::rename(
        fixture.0.join(guide),
        fixture.0.join(guide).with_file_name(native_name),
    )
    .unwrap();
    let lookalike = "plugins/other/instructions/guide\u{fffd}.md";
    fixture.source(lookalike, "Guides.", "", "CLEAN-GUIDE");

    for command in ["build", "lint"] {
        let result = filtered(&fixture, command, "demo");
        assert_eq!(result.code, Some(1), "{command}: {}", result.stderr);
        let findings = lines_with(&result.stderr, "WLC016");
        assert_eq!(findings.len(), 1, "{command}: {}", result.stderr);
        assert!(
            findings[0].contains(r#""plugins/other/instructions/guide\xFE.md""#)
                && !findings[0].contains(lookalike),
            "{command}: {}",
            result.stderr
        );
    }
}

/// Every render registers the project fragments, so a non-UTF-8 one stops lint's dry run.
#[test]
fn lint_keeps_an_excluded_contributor_error_beside_a_fatal_dry_run_read() {
    let fixture = excluded_contributor_fixture("excluded-merged-read");
    fixture.write("fragments/broken.md", b"\xff\xfe\n");
    let broken_fragment = Path::new("fragments").join("broken.md");

    for plugin in [Some("demo"), None] {
        let lint = match plugin {
            Some(plugin) => filtered(&fixture, "lint", plugin),
            None => run(fixture.cmd("lint")),
        };
        assert_eq!(lint.code, Some(1), "{plugin:?}: {}", lint.stderr);
        let failed = lines_with(&lint.stderr, "WLT001");
        assert!(
            !failed.is_empty()
                && failed
                    .iter()
                    .all(|line| line.contains(broken_fragment.to_str().unwrap())),
            "{plugin:?}: {}",
            lint.stderr
        );
        // One finding: the core lint copy and the dry-run copy collapse when unfiltered.
        let invalid = lines_with(&lint.stderr, "WLC016");
        assert_eq!(invalid.len(), 1, "{plugin:?}: {}", lint.stderr);
        assert!(
            invalid[0].starts_with("error[")
                && invalid[0].contains("[other]")
                && invalid[0].contains("targets.codex.when.ghost")
                && invalid[0].contains("guide → codex"),
            "{plugin:?}: {}",
            lint.stderr
        );
        if plugin.is_some() {
            assert_eq!(lines_with(&lint.stderr, "[other]"), invalid);
        }
    }
}

/// A malformed root variant in plugin `a` must not hide plugin `b`'s held effort.
#[test]
fn a_malformed_root_variant_keeps_another_plugins_rejected_effort() {
    let fixture = published_root_variant_fixture("root-variant");
    let rename = |from: &str, to: &str| fs::rename(fixture.0.join(from), fixture.0.join(to));

    let held = held_effort_control(&fixture, fixture.build("dist"));
    let agent_before = fixture.bytes(B_REVIEWER_ROLE);
    assert_eq!(agent_before, b"REVIEW-BODY\n");
    let zip_before = fixture.bytes("out/codex.zip");

    rename(VALID_VARIANT, MALFORMED_VARIANT).unwrap();
    let assert_both = |command: &str, stderr: &str| {
        assert_variant_and_effort(command, stderr, &held);
    };
    let build = run(fixture.build("dist"));
    assert_eq!(build.code, Some(1), "{}", build.stderr);
    assert_both("build", &build.stderr);
    assert_eq!(fixture.bytes(B_REVIEWER_ROLE), agent_before);

    let failed = run(fixture.codex_zip());
    assert_eq!(failed.code, Some(1), "{}", failed.stderr);
    assert_both("zip", &failed.stderr);
    assert_eq!(fixture.bytes("out/codex.zip"), zip_before);

    let preview = run(fixture.cmd("preview"));
    assert_eq!(preview.code, Some(1), "{}", preview.stderr);
    assert_both("preview", &preview.stderr);
    assert!(
        !preview.stdout.contains("REVIEW-BODY"),
        "{}",
        preview.stdout
    );

    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    assert_both("lint", &lint.stderr);

    rename(MALFORMED_VARIANT, VALID_VARIANT).unwrap();
    let fixed = run(fixture.build("dist"));
    assert!(fixed.success, "{}", fixed.stderr);
    assert!(!fixed.stderr.contains("WLP019"), "{}", fixed.stderr);
    assert_eq!(lines_with(&fixed.stderr, "WLC017"), [held.as_str()]);
}

#[test]
fn an_inactive_nested_condition_keeps_the_direct_held_effort() {
    let fixture = Fixture::new(
        "inactive-nested-effort",
        &format!("targets: {{supported: [codex]}}\n{FAST_PARAM}"),
    );
    let commands = || {
        codex_commands(&fixture, fixture.build("dist"))
            .into_iter()
            .chain([
                ("lint", fixture.cmd("lint")),
                ("tokens", fixture.cmd("tokens")),
            ])
    };
    fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    model_reasoning_effort: ultra\n    when: {fast: {description: Other.}}\n",
        );
    let expected_warnings: Vec<_> = commands()
        .map(|(command, invocation)| {
            let control = run(invocation);
            assert!(control.success, "{command}: {}", control.stderr);
            assert!(
                !control.stderr.contains("WLC016"),
                "{command}: {}",
                control.stderr
            );
            let stderr = control.stderr.replace('\\', "/");
            let warning = effort_line(&stderr, "model_reasoning_effort", AGENT);
            assert!(warning.starts_with("warning["), "{command}: {warning}");
            (command, vec![warning.to_owned()])
        })
        .collect();
    let agent_path = format!("dist/{CODEX_AGENT}");
    let agent_before = fixture.bytes(&agent_path);
    let zip_before = fixture.bytes("out/codex.zip");

    let payloads = ["description: Other.", "model_reasoning_effort: low"];
    let warnings_by_payload = payloads.map(|payload| {
        write_nested_condition(&fixture, payload);
        let warnings: Vec<_> = commands()
            .map(|(command, invocation)| {
                let failed = run(invocation);
                assert_nested_condition_rejected(command, &failed);
                let warnings: Vec<_> = lines_with(&failed.stderr, "WLC017")
                    .into_iter()
                    .map(|line| line.replace('\\', "/"))
                    .collect();
                (command, warnings)
            })
            .collect();
        assert_eq!(fixture.bytes(&agent_path), agent_before, "{payload}");
        assert_eq!(fixture.bytes("out/codex.zip"), zip_before, "{payload}");
        (payload, warnings)
    });
    assert_eq!(
        warnings_by_payload,
        payloads.map(|payload| (payload, expected_warnings.clone()))
    );
}

#[test]
fn a_nested_condition_with_a_possible_effort_writer_suppresses_the_held_effort() {
    for (tag, default, param) in [
        ("active-nested-effort", true, None),
        ("unresolved-nested-effort", false, Some("fast=maybe")),
    ] {
        let fixture = Fixture::new(
            tag,
            &format!(
                "targets: {{supported: [codex]}}\nparameters:\n  fast: {{type: bool, default: {default}}}\n"
            ),
        );
        write_nested_condition(&fixture, "model_reasoning_effort: low");
        let commands = codex_commands(&fixture, fixture.build("dist"))
            .into_iter()
            .chain([("tokens", fixture.cmd("tokens"))])
            .chain(param.is_none().then(|| ("lint", fixture.cmd("lint"))));
        for (command, mut invocation) in commands {
            if let Some(param) = param {
                invocation.args(["--param", param]);
            }
            let failed = run(invocation);
            assert_nested_condition_rejected(command, &failed);
            if param.is_some() {
                assert_fast_error(command, &failed.stderr);
            }
            assert!(
                !failed.stderr.contains("WLC017"),
                "{command}: {}",
                failed.stderr
            );
        }
        assert!(!fixture.0.join("dist/codex").exists());
        assert!(!fixture.0.join("out/codex.zip").exists());
    }
}
