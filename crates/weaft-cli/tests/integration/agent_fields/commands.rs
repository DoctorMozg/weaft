use super::*;

const INVALID: &str = "targets:\n  codex:\n    when:\n      ghost: {model: gpt-6.2-sol}\n";

fn reviewer(fixture: &Fixture, root: &str, overrides: &str, body: &str) {
    fixture.source(
        &format!("{root}agents/reviewer.md"),
        "Reviews files.",
        overrides,
        body,
    );
}

/// Exactly one WLC016 line, naming the ghost selector, the reviewer and Codex.
fn assert_reports_ghost(stderr: &str, plugin: Option<&str>) {
    let findings = lines_with(stderr, "WLC016");
    assert_eq!(findings.len(), 1, "{stderr}");
    let line = findings[0];
    assert!(
        line.starts_with("error[")
            && line.contains("targets.codex.when.ghost")
            && line.contains("reviewer")
            && line.contains("codex")
            && plugin.is_none_or(|plugin| line.contains(&format!("[{plugin}]"))),
        "{stderr}"
    );
}

#[test]
fn a_flat_build_withholds_the_failing_host_and_builds_the_later_clean_host() {
    let fixture = Fixture::new(
        "flat-build",
        "targets: {supported: [codex, claude-code]}\nparameters:\n  fast: {type: bool, default: true}\n",
    );
    reviewer(
        &fixture,
        "",
        "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n",
        "First body.",
    );
    fixture.build("dist").assert().success();
    let codex_before = fixture.bytes(&format!("dist/{CODEX_AGENT}"));
    assert_eq!(
        toml_value(&String::from_utf8_lossy(&codex_before), "model"),
        Some("gpt-6.2-sol")
    );

    reviewer(&fixture, "", INVALID, "Second body.");
    let build = run(fixture.build("dist"));
    assert_eq!(build.code, Some(1), "{}", build.stderr);
    assert_reports_ghost(&build.stderr, None);
    assert_eq!(fixture.bytes(&format!("dist/{CODEX_AGENT}")), codex_before);
    assert!(
        fixture
            .read(&format!("dist/{CLAUDE_AGENT}"))
            .contains("Second body."),
        "the later clean host must still build"
    );
}

#[test]
fn a_collection_build_attributes_the_plugin_and_keeps_prior_output() {
    let fixture = Fixture::new(
        "collection-build",
        "plugins_dir: plugins\ntargets: {supported: [codex, claude-code]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\nparameters:\n  inherited: {type: bool, default: true}\n",
    );
    fixture.write(
            "plugins/demo/plugin.yaml",
            "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\nparameters:\n  local: {type: bool, default: true}\n",
        );
    reviewer(
        &fixture,
        "plugins/demo/",
        "targets:\n  codex:\n    when:\n      local: {model: gpt-6.2-sol}\n",
        "First body.",
    );
    fixture.source(
        "plugins/demo/agents/helper.md",
        "Helps.",
        "targets:\n  codex:\n    when:\n      inherited: {model: gpt-6.1-terra}\n",
        "Help.",
    );
    for name in ["reviewer", "helper"] {
        fixture.source(
            &format!("plugins/demo/skills/call-{name}.md"),
            "Dispatches the role.",
            "",
            &format!("{{{{ dispatch('{name}') }}}}"),
        );
    }
    fixture.build("dist").assert().success();
    let role = "dist/codex/plugins/demo/roles/reviewer.md";
    let dispatch = "dist/codex/plugins/demo/skills/call-reviewer/SKILL.md";
    let role_before = fixture.bytes(role);
    let dispatch_before = fixture.bytes(dispatch);
    assert_eq!(role_before, b"First body.\n");
    assert_eq!(
        fixture.read("dist/codex/plugins/demo/roles/helper.md"),
        "Help.\n"
    );
    for (name, model) in [("reviewer", "gpt-6.2-sol"), ("helper", "gpt-6.1-terra")] {
        let skill = fixture.read(&format!(
            "dist/codex/plugins/demo/skills/call-{name}/SKILL.md"
        ));
        assert!(skill.contains(&format!("roles/{name}.md")), "{skill}");
        let pin = format!("\"model\": \"{model}\"");
        assert!(skill.contains(&pin), "{skill}");
    }

    reviewer(&fixture, "plugins/demo/", INVALID, "Second body.");
    let build = run(fixture.build("dist"));
    assert_eq!(build.code, Some(1), "{}", build.stderr);
    assert_reports_ghost(&build.stderr, Some("demo"));
    assert_eq!(fixture.bytes(role), role_before);
    assert_eq!(fixture.bytes(dispatch), dispatch_before);
    assert!(
        fixture
            .read("dist/claude-code/plugins/demo/agents/reviewer.md")
            .contains("Second body."),
        "the later clean host must still build"
    );
}

#[test]
fn a_host_zip_failure_keeps_the_existing_archive() {
    let fixture = Fixture::new("zip", "targets: {supported: [codex]}\n");
    reviewer(&fixture, "", "", "First body.");
    assert!(run(fixture.codex_zip()).success);
    let before = fixture.bytes("out/codex.zip");

    reviewer(&fixture, "", INVALID, "Second body.");
    let failed = run(fixture.codex_zip());
    assert_eq!(failed.code, Some(1), "{}", failed.stderr);
    assert_reports_ghost(&failed.stderr, None);
    assert_eq!(fixture.bytes("out/codex.zip"), before);
}

/// A WLC016 `bad` agent, a WLC017 `m-padded` agent and a `broken` agent whose body fails to
/// render on Codex only. The names choose the source order.
fn mixed_failures(fixture: &Fixture, bad: &str, broken: &str) {
    let withheld = "targets:\n  codex:\n    when: false\n";
    fixture.source(&format!("agents/{bad}.md"), "Bad.", withheld, "Bad body.");
    let padded = "targets:\n  codex:\n    model: \" gpt-6.2-sol \"\n";
    fixture.source("agents/m-padded.md", "Padded.", padded, "Padded body.");
    let body = "{% if host.id == \"codex\" %}{{ missing_value }}{% endif %}Broken body.";
    fixture.source(&format!("agents/{broken}.md"), "Broken.", "", body);
}

fn assert_mixed(stderr: &str, bad: &str, broken: &str) {
    let invalid = lines_with(stderr, "WLC016");
    assert_eq!(invalid.len(), 1, "{stderr}");
    assert!(invalid[0].contains(bad), "{stderr}");
    let unmapped = lines_with(stderr, "WLC017");
    assert_eq!(unmapped.len(), 1, "{stderr}");
    assert!(unmapped[0].contains("m-padded"), "{stderr}");
    let render = format!("template render failed for codex: {broken}");
    assert!(stderr.contains(&render), "{stderr}");
}

#[test]
fn override_findings_survive_an_independent_render_error_in_either_order() {
    for (bad, broken) in [("a-bad", "z-broken"), ("z-bad", "a-broken")] {
        let fixture = Fixture::new(
            &format!("mixed-{bad}"),
            "targets: {supported: [codex, claude-code]}\n",
        );
        reviewer(&fixture, "", "", "First body.");
        fixture.build("dist").assert().success();
        let codex_before = fixture.bytes(&format!("dist/{CODEX_AGENT}"));

        reviewer(&fixture, "", "", "Second body.");
        mixed_failures(&fixture, bad, broken);
        let build = run(fixture.build("dist"));
        assert_eq!(build.code, Some(1), "{}", build.stderr);
        assert_mixed(&build.stderr, bad, broken);
        assert_eq!(fixture.bytes(&format!("dist/{CODEX_AGENT}")), codex_before);
        assert!(
            fixture
                .read(&format!("dist/{CLAUDE_AGENT}"))
                .contains("Second body."),
            "the later clean host must still build"
        );

        let zip = run(fixture.codex_zip());
        assert_eq!(zip.code, Some(1), "{}", zip.stderr);
        assert_mixed(&zip.stderr, bad, broken);
        assert!(!fixture.0.join("out/codex.zip").exists());

        let mut preview = fixture.cmd("preview");
        preview.args(["--target", "codex"]);
        let preview = run(preview);
        assert_eq!(preview.code, Some(1), "{}", preview.stderr);
        assert_mixed(&preview.stderr, bad, broken);
        assert!(
            !preview.stdout.contains("Padded body."),
            "{}",
            preview.stdout
        );
    }
}

#[test]
fn a_render_error_without_a_withheld_host_stays_fatal_and_keeps_its_findings() {
    let fixture = Fixture::new(
        "mixed-fatal",
        "targets: {supported: [codex, claude-code]}\n",
    );
    let padded = "targets:\n  codex:\n    model: \" gpt-6.2-sol \"\n";
    fixture.source("agents/m-padded.md", "Padded.", padded, "Padded body.");
    let body = "{% if host.id == \"codex\" %}{{ missing_value }}{% endif %}Broken body.";
    fixture.source("agents/a-broken.md", "Broken.", "", body);
    let build = run(fixture.build("dist"));
    assert_eq!(build.code, Some(1), "{}", build.stderr);
    assert_eq!(
        lines_with(&build.stderr, "WLC017").len(),
        1,
        "{}",
        build.stderr
    );
    assert!(
        build
            .stderr
            .contains("template render failed for codex: a-broken"),
        "{}",
        build.stderr
    );
    assert!(
        !fixture.0.join("dist/claude-code").exists(),
        "a render error without a withheld host still stops the build"
    );
}

/// Two rejected mapped values with an agent between them that fails to render on Codex.
fn rejected_around_a_failure(fixture: &Fixture, padded: &str, held: &str) {
    let model = "targets:\n  codex:\n    model: \" gpt-6.2-sol \"\n";
    let path = format!("agents/{padded}.md");
    fixture.source(&path, "Padded.", model, "Padded body.");
    let effort = "targets:\n  codex: {model_reasoning_effort: ultra}\n";
    let path = format!("agents/{held}.md");
    fixture.source(&path, "Held.", effort, "Held body.");
    let body = "{% if host.id == \"codex\" %}{{ missing_value }}{% endif %}Broken body.";
    fixture.source("agents/m-broken.md", "Broken.", "", body);
}

fn assert_rejected_around(command: &str, stderr: &str, padded: &str, held: &str) {
    let unmapped = lines_with(stderr, "WLC017");
    assert_eq!(unmapped.len(), 2, "{command}: {stderr}");
    for (name, path, value) in [
        (padded, "`targets.codex.model` ", "` gpt-6.2-sol `"),
        (held, "`targets.codex.model_reasoning_effort` ", "`ultra`"),
    ] {
        assert!(
            unmapped
                .iter()
                .any(|line| line.contains(name) && line.contains(path) && line.contains(value)),
            "{command} {name}: {stderr}"
        );
    }
    let render = if command == "lint" {
        lines_with(stderr, "WLT001")
            .iter()
            .any(|line| line.contains("m-broken"))
    } else {
        stderr.contains("template render failed for codex: m-broken")
    };
    assert!(render, "{command}: {stderr}");
}

/// ADR-0030 confirmation 3: an unrelated render failure between two rejected values.
#[test]
fn two_rejected_values_survive_a_render_error_between_them_in_either_order() {
    for (padded, held) in [("a-padded", "z-held"), ("z-padded", "a-held")] {
        let fixture = Fixture::new(
            &format!("between-{padded}"),
            "targets: {supported: [codex]}\n",
        );
        reviewer(&fixture, "", "", "First body.");
        fixture.build("dist").assert().success();
        assert!(run(fixture.codex_zip()).success);
        let codex_before = fixture.bytes(&format!("dist/{CODEX_AGENT}"));
        let zip_before = fixture.bytes("out/codex.zip");

        rejected_around_a_failure(&fixture, padded, held);
        let build = run(fixture.build("dist"));
        assert_eq!(build.code, Some(1), "{}", build.stderr);
        assert_rejected_around("build", &build.stderr, padded, held);
        assert_eq!(fixture.bytes(&format!("dist/{CODEX_AGENT}")), codex_before);

        let failed = run(fixture.codex_zip());
        assert_eq!(failed.code, Some(1), "{}", failed.stderr);
        assert_rejected_around("zip", &failed.stderr, padded, held);
        assert_eq!(fixture.bytes("out/codex.zip"), zip_before);

        let preview = run(fixture.cmd("preview"));
        assert_eq!(preview.code, Some(1), "{}", preview.stderr);
        assert_rejected_around("preview", &preview.stderr, padded, held);
        assert!(!preview.stdout.contains("body."), "{}", preview.stdout);

        let lint = run(fixture.cmd("lint"));
        assert_eq!(lint.code, Some(1), "{}", lint.stderr);
        assert_rejected_around("lint", &lint.stderr, padded, held);
    }
}

#[test]
fn preview_prints_no_body_for_an_invalid_artifact() {
    let fixture = Fixture::new("preview", "targets: {supported: [codex]}\n");
    reviewer(&fixture, "", INVALID, "UNIQUE-REVIEWER-BODY");
    let preview = run(fixture.cmd("preview"));
    assert_eq!(preview.code, Some(1), "{}", preview.stderr);
    assert_reports_ghost(&preview.stderr, None);
    assert!(
        !preview.stdout.contains("UNIQUE-REVIEWER-BODY"),
        "{}",
        preview.stdout
    );
}

#[test]
fn lint_reports_the_conditional_override_error() {
    let fixture = Fixture::new("lint", "targets: {supported: [codex]}\n");
    reviewer(&fixture, "", INVALID, "Review files.");
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    assert_reports_ghost(&lint.stderr, None);
}

#[test]
fn tokens_skips_the_invalid_artifact_reports_later_ones_and_fails() {
    let fixture = Fixture::new("tokens", "targets: {supported: [codex]}\n");
    fixture.source(
        "agents/alpha.md",
        "Reviews files.",
        "targets:\n  codex:\n    when:\n      ghost: {model: gpt-6.2-sol}\n",
        "Alpha body.",
    );
    fixture.source("agents/zeta.md", "Helps.", "", "Zeta body.");
    let tokens = run(fixture.cmd("tokens"));
    // `main` maps every command error to `ExitCode::FAILURE`.
    assert_eq!(tokens.code, Some(1), "{}", tokens.stderr);
    assert!(
        lines_with(&tokens.stderr, "WLC016")
            .iter()
            .any(|line| line.contains("targets.codex.when.ghost") && line.contains("alpha")),
        "{}",
        tokens.stderr
    );
    assert!(
        tokens.stdout.contains("zeta (subagent)"),
        "{}",
        tokens.stdout
    );
    assert!(!tokens.stdout.contains("alpha"), "{}", tokens.stdout);
}

#[test]
fn tokens_reports_a_host_validation_error_and_counts_later_artifacts() {
    let fixture = Fixture::new(
        "tokens-pi",
        "targets: {supported: [pi], pi: {subagents: pi-subagents-0.90.0}}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    fixture.source(
        "agents/a-bad.md",
        "Reviews files.",
        "targets:\n  pi:\n    when:\n      fast: {model: flash}\n",
        "Bad body.",
    );
    fixture.source("agents/z-valid.md", "Helps.", "", "Valid body.");
    let tokens = run(fixture.cmd("tokens"));
    assert_eq!(tokens.code, Some(1), "{}", tokens.stderr);
    let rejected = lines_with(&tokens.stderr, "a-bad");
    assert_eq!(rejected.len(), 1, "{}", tokens.stderr);
    assert!(
        rejected[0].starts_with("error[WLC003") && rejected[0].contains("pi"),
        "{}",
        tokens.stderr
    );
    assert!(
        tokens.stdout.contains("z-valid (subagent)"),
        "{}",
        tokens.stdout
    );
    assert!(!tokens.stdout.contains("a-bad"), "{}", tokens.stdout);
}

#[test]
fn strict_lint_counts_a_selector_only_boolean_as_referenced() {
    let manifest = |extra: &str| {
        format!(
            "targets: {{supported: [codex]}}\nlint: {{rules: {{WLT002: error}}}}\nparameters:\n  fast: {{type: bool, default: false}}\n{extra}"
        )
    };
    let fixture = Fixture::new("strict-selector", &manifest(""));
    reviewer(
        &fixture,
        "",
        "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n",
        "Review files.",
    );
    let lint = run({
        let mut command = fixture.cmd("lint");
        command.arg("--strict");
        command
    });
    assert!(lint.success, "{}", lint.stderr);
    assert!(!lint.stderr.contains("WLT002"), "{}", lint.stderr);

    fixture.write(
        "weaft.yaml",
        format!(
            "name: fixture\nversion: 0.1.0\n{}",
            manifest("  idle: {type: bool, default: false}\n")
        ),
    );
    let control = run({
        let mut command = fixture.cmd("lint");
        command.arg("--strict");
        command
    });
    assert_eq!(control.code, Some(1), "{}", control.stderr);
    let unused = lines_with(&control.stderr, "WLT002");
    assert_eq!(unused.len(), 1, "{}", control.stderr);
    assert!(
        unused[0].starts_with("error[") && unused[0].contains("`idle`"),
        "{}",
        control.stderr
    );
}
