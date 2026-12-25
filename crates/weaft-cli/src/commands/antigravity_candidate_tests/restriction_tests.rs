//! The restriction and version checks of the candidate package.

use super::*;

#[test]
fn antigravity_candidate_withholds_missing_version() {
    let fixture = Fixture::new();
    let published = fixture.seed();
    fixture.edit(PACKAGE_MANIFEST, |s| s.replace("version: 1.2.3\n", ""));
    let run = fixture.build(&["--sourcemap"]);
    expect_exit(&run, 1);
    let fragments = ["review-kit", "antigravity", "version"];
    assert_error(&run, "WLP005", &fragments);
    published.expect_directory_preserved(&fixture);

    published.expect_zip_preserved(&fixture, &[], "WLP005", &fragments);
    let fresh = fixture.out.join("new");
    let run = fixture.run(&["build", "--out", fresh.to_str().unwrap(), "--sourcemap"]);
    expect_exit(&run, 1);
    assert_error(&run, "WLP005", &fragments);
    assert!(!fresh.join(CANDIDATE.id).exists());
    assert!(!fresh.join(SIDECAR).exists());
    assert!(fresh.join("claude-code").join(SKILL).is_file());
}

fn additional_fields(agent: &str, fields: &str) -> String {
    agent.replacen(
        "main_agent: false\n",
        &format!("main_agent: false\n{fields}"),
        1,
    )
}

fn override_fields(agent: &str, fields: &str) -> String {
    agent.replace(
        "    model: flash\n    when:",
        &format!("    model: flash\n{fields}    when:"),
    )
}

#[test]
fn antigravity_candidate_restriction_is_hard_in_selected_package() {
    let fixture = Fixture::new();
    let baseline = fixture.seed();
    let original = fs::read_to_string(fixture.root.join(AGENT)).unwrap();
    // This independent finding stays subject to WLC003 even when the reviewer is rejected.
    fixture.edit(SKILL, |s| {
        s.replace(
            "description: Review a change.",
            "description: Review a change.\nallowed_tools: [Read]",
        )
    });
    let variants = [
        (
            override_fields(&original, "    inherit_mcp: false\n"),
            "targets.antigravity.inherit_mcp",
            false,
        ),
        (
            original.replace("      fast:\n", "      fast:\n        inherit_mcp: false\n"),
            "targets.antigravity.when.fast.inherit_mcp",
            true,
        ),
        (
            override_fields(
                &additional_fields(&original, "readonly: true\ntools: [Read, Bash]\n"),
                "    tools: [read_file]\n",
            ),
            "targets.antigravity.tools",
            false,
        ),
    ];
    for (text, leaf, activate) in variants {
        fixture.edit(AGENT, |_| text);
        check_restriction_lint(&fixture, leaf);
        let params: &[&str] = if activate {
            &["--param", "fast=true"]
        } else {
            &[]
        };
        let mut build = vec!["--sourcemap"];
        build.extend_from_slice(params);
        let run = fixture.build(&build);
        expect_exit(&run, 1);
        let fragments = ["review-kit", "reviewer", CANDIDATE.id, AGENT, leaf];
        assert_error(&run, "WLC018", &fragments);
        if leaf == "targets.antigravity.tools" {
            assert_error(&run, "WLC018", &["readonly", "Bash", "tools[1]", AGENT]);
        }
        baseline.expect_directory_preserved(&fixture);
        check_preview_and_tokens(&fixture, params, "WLC018", &fragments);
        baseline.expect_zip_preserved(&fixture, params, "WLC018", &fragments);
    }
    check_inactive_overrides(&fixture, &original);
    verify_source_roundtrip(&fixture, &original);
}

fn check_restriction_lint(fixture: &Fixture, leaf: &str) {
    let manifest = fs::read_to_string(fixture.root.join(MANIFEST)).unwrap();
    for (config, advisory) in [
        ("", true),
        ("\nlint: {rules: {WLC003: off}}\n", false),
        ("\nlint: {rules: {WLC003: warn}}\n", true),
        ("\nlint: {allow: {WLC003: [subagent:reviewer]}}\n", true),
    ] {
        fixture.edit(MANIFEST, |_| {
            format!("{}{config}", manifest.split("\nlint:").next().unwrap())
        });
        let (exit, diags) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
        assert_eq!(exit, ExitCode::FAILURE, "{diags:#?}");
        assert_lint_error(&diags, &rules::WLC018, AGENT, "reviewer", leaf);
        assert!(
            !diags
                .iter()
                .any(|d| [&rules::WLC003, &rules::WLC005].contains(&d.rule())
                    && d.message.contains(leaf)),
            "{diags:#?}"
        );
        assert_eq!(
            diags.iter().any(|d| d.rule() == &rules::WLC003
                && !d.is_error()
                && d.field_covers(Some(CANDIDATE.id), "allowed_tools")
                && d.artifact.as_ref().is_some_and(|a| a.name == "review")
                && d.message.contains("allowed_tools")),
            advisory,
            "{diags:#?}"
        );
    }
    fixture.edit(MANIFEST, |_| manifest);
}

pub(super) fn check_preview_and_tokens(
    fixture: &Fixture,
    params: &[&str],
    rule: &str,
    fragments: &[&str],
) {
    let mut preview = vec!["preview", "--target", CANDIDATE.id];
    preview.extend_from_slice(params);
    let run = fixture.run(&preview);
    expect_exit(&run, 1);
    assert_error(&run, rule, fragments);
    assert!(!stdout(&run).contains("# preview:"), "{run:?}");
    assert!(!stdout(&run).contains("Review the changes for"), "{run:?}");

    let mut tokens = vec!["tokens"];
    tokens.extend_from_slice(params);
    let run = fixture.run(&tokens);
    assert_tokens(&run, true);
    assert_error(&run, rule, fragments);
}

fn check_inactive_overrides(fixture: &Fixture, original: &str) {
    fixture.edit(AGENT, |_| original.to_owned());
    let (exit, diagnostics) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
    assert_eq!(exit, ExitCode::SUCCESS, "{diagnostics:#?}");
    for (replacement, rule, subject) in [
        (
            "        inherit_mcp: false\n        description: Fast candidate reviewer.",
            &rules::WLC018,
            "targets.antigravity.when.fast.inherit_mcp",
        ),
        (
            "        when: {fast: {description: Invalid nesting.}}",
            &rules::WLC016,
            "targets.antigravity.when.fast.when",
        ),
    ] {
        fixture.edit(AGENT, |_| {
            original.replace("        description: Fast candidate reviewer.", replacement)
        });
        let (exit, diags) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
        assert_eq!(exit, ExitCode::FAILURE, "{diags:#?}");
        assert_lint_error(&diags, rule, AGENT, "reviewer", subject);
    }
}

fn verify_source_roundtrip(fixture: &Fixture, original: &str) {
    fixture.edit(AGENT, |_| {
        override_fields(original, "    inherit_mcp: false\n")
    });
    let archive = fixture.out.join("source.zip");
    let run = fixture.run(&[
        "bundle-source",
        fixture.root.to_str().unwrap(),
        "--out",
        archive.to_str().unwrap(),
    ]);
    expect_exit(&run, 0);
    let extracted = tempfile::tempdir().unwrap();
    for (path, (bytes, _)) in zip_members(&fs::read(archive).unwrap()) {
        write(&extracted.path().join(path), bytes);
    }
    let run = invoke(
        extracted.path(),
        &[
            "build",
            "--target",
            CANDIDATE.id,
            "--out",
            fixture.out.to_str().unwrap(),
        ],
    );
    expect_exit(&run, 1);
    assert_error(
        &run,
        "WLC018",
        &[
            "review-kit",
            "reviewer",
            CANDIDATE.id,
            AGENT,
            "targets.antigravity.inherit_mcp",
        ],
    );
}
