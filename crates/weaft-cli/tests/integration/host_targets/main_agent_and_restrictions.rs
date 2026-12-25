use super::*;

const ANTIGRAVITY_SIDECAR: &str = ".weaft/antigravity.sourcemap.json";

const CLAUDE_SKILL: &str = "claude-code/skills/review/SKILL.md";

fn assert_no_antigravity_wlc003_error(text: &str) {
    let adapted: Vec<_> = error_lines(text, "WLC003")
        .into_iter()
        .filter(|line| line.contains("antigravity"))
        .collect();
    assert!(adapted.is_empty(), "{text}");
}

/// WLC003 or WLC005 lines of any severity that report `main_agent`.
fn main_agent_field_findings(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| {
            (line.contains("[WLC003 ") || line.contains("[WLC005 ")) && line.contains("main_agent")
        })
        .collect()
}

/// Restrictions and the fragments their WLC018 line must name besides the artifact and source.
const RESTRICTIONS: &[(&str, &[&str])] = &[
    ("tools: [Read]\n", &["tools"]),
    ("tools: []\n", &["tools", "empty"]),
    ("tools: [1]\n", &["tools"]),
    ("readonly: true\n", &["readonly"]),
    (
        "readonly: true\ntools: [Read, Bash]\n",
        &["readonly", "`Bash`", "`tools[1]`"],
    ),
    (
        "readonly: true\ntools: [\"Bash(git *)\"]\n",
        &["readonly", "`Bash(git *)`", "`tools[0]`"],
    ),
    (
        "readonly: true\ntools: [Read, Grep, \"Bash(git *)\", Bash]\n",
        &["readonly", "`Bash(git *)`", "`tools[2]`"],
    ),
    ("inheritMcp: false\n", &["inheritMcp"]),
    (
        "targets:\n  antigravity:\n    when:\n      fast:\n        tools: Read\n",
        &["targets.antigravity.when.fast.tools"],
    ),
];

/// Unadmitted override keys at the direct, active and inactive positions, with their authored leaf.
fn override_restrictions() -> Vec<(String, String)> {
    let mut cases = Vec::new();
    for (key, value) in [
        ("tools", "[read_file]"),
        ("command_execution_policy", "sandbox"),
        ("inherit_customizations", "false"),
        ("inherit_mcp", "false"),
        ("commandExecutionPolicy", "sandbox"),
        ("mainAgent", "true"),
        ("frobnicate", "1"),
    ] {
        cases.push((
            format!("targets:\n  antigravity:\n    {key}: {value}\n"),
            format!("targets.antigravity.{key}"),
        ));
        for param in ["fast", "slow"] {
            cases.push((
                format!(
                    "targets:\n  antigravity:\n    when:\n      {param}:\n        {key}: {value}\n"
                ),
                format!("targets.antigravity.when.{param}.{key}"),
            ));
        }
    }
    cases
}

fn assert_restriction_error(fixture: &Fixture, fields: &str, leaves: &[&str]) {
    fixture.agent("alpha", "A.", fields, PARAM_USE_BODY);
    let lint = fixture.run("lint", &[]);
    assert!(!lint.ok, "{fields}: {}", lint.all());
    let source = Path::new("agents").join("alpha.md");
    let mut fragments = vec!["alpha", "antigravity", source.to_str().unwrap()];
    fragments.extend_from_slice(leaves);
    assert_error(&lint.stderr, "WLC018", &fragments);
    assert_no_antigravity_wlc003_error(&lint.stderr);
}

/// Wrong shapes the frontmatter loader rejects for every host: `(fields, key, expected type)`.
const LOADER_REJECTED_SHAPES: [(&str, &str, &str); 3] = [
    ("tools: Read\n", "tools", "expected a sequence"),
    ("readonly: \"yes\"\n", "readonly", "expected a boolean"),
    ("readonly: 1\n", "readonly", "expected a boolean"),
];

/// Build keeps the prior Antigravity tree and sidecar while refreshing the other hosts.
fn assert_restriction_withholds_antigravity(fixture: &Fixture, lint: &str) {
    fixture.agent("alpha", "A.", "", ALPHA_BODY);
    fixture.agent("beta", "B.", "", "Beta body.");
    fixture.prompt(SKILL, "review", "", "Version 0.");
    fixture.build("dist").arg("--sourcemap").assert().success();
    let before = tree(&fixture.built_path("dist", "antigravity"));
    let map = fixture.bytes("dist", ANTIGRAVITY_SIDECAR);

    for (index, (fields, leaf)) in [
        ("tools: [Read]\n", "tools"),
        (
            "targets: {antigravity: {when: false}}\n",
            "targets.antigravity.when",
        ),
        (
            "targets:\n  antigravity:\n    when:\n      slow:\n        inherit_mcp: false\n",
            "targets.antigravity.when.slow.inherit_mcp",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        fixture.agent(
            "alpha",
            "A.",
            fields,
            &format!("{ALPHA_BODY} {PARAM_USE_BODY}"),
        );
        let version = format!("Version {}.", index + 1);
        fixture.prompt(SKILL, "review", "", &version);

        let build = fixture.run_build("dist", &["--sourcemap"]);
        assert!(!build.ok, "{lint}{fields}: {}", build.stderr);
        assert_error(&build.stderr, "WLC018", &["alpha", "antigravity", leaf]);
        assert_eq!(
            tree(&fixture.built_path("dist", "antigravity")),
            before,
            "{lint}"
        );
        assert_eq!(fixture.bytes("dist", ANTIGRAVITY_SIDECAR), map, "{lint}");
        assert!(
            fixture.read("dist", PI_SKILL).contains(&version),
            "{lint}{}",
            build.stderr
        );
        assert!(
            fixture.read("dist", CLAUDE_SKILL).contains(&version),
            "{lint}{}",
            build.stderr
        );

        assert_restricted_preview_and_tokens(fixture, leaf);
    }
}

/// Preview shows no rejected body; tokens skip only the rejected row and fail.
fn assert_restricted_preview_and_tokens(fixture: &Fixture, leaf: &str) {
    let preview = fixture.run("preview", &["--target", "antigravity"]);
    assert!(!preview.ok, "{}", preview.all());
    assert_error(&preview.stderr, "WLC018", &["alpha", leaf]);
    assert!(!preview.stdout.contains(ALPHA_BODY), "{}", preview.stdout);

    let tokens = fixture.run("tokens", &[]);
    assert!(!tokens.ok, "{}", tokens.all());
    assert_error(&tokens.all(), "WLC018", &["alpha", leaf]);
    let antigravity = token_rows(&tokens.stdout, "antigravity");
    assert!(!antigravity.contains("  alpha (subagent)"), "{antigravity}");
    assert!(antigravity.contains("  beta (subagent)"), "{antigravity}");
    assert!(
        token_rows(&tokens.stdout, "pi").contains("  review:"),
        "{}",
        tokens.stdout
    );
    assert!(
        token_rows(&tokens.stdout, "claude-code").contains("  alpha (subagent)"),
        "{}",
        tokens.stdout
    );
}

#[test]
fn malformed_main_agent_cannot_be_configured_away() {
    let hosts = "targets: {supported: [antigravity, pi]}\n";
    let fixture = Fixture::new("main-agent-config", hosts);
    fixture.agent("alpha", "A.", "", ALPHA_BODY);
    fixture.prompt(SKILL, "review", "", "Version 0.");
    assert!(fixture.run_build("dist", &["--sourcemap"]).ok);
    let before = tree(&fixture.built_path("dist", "antigravity"));
    let map = fixture.bytes("dist", ANTIGRAVITY_SIDECAR);

    fixture.agent("alpha", "A.", "main_agent: 1\n", ALPHA_BODY);
    for (index, lint) in [
        "lint: {rules: {WL: off}}\n",
        "lint: {rules: {WLS: off}}\n",
        "lint: {rules: {WLS: warn}}\n",
        "lint: {rules: {WLS015: warn}}\n",
        "lint: {rules: {WLC003: off, WLC005: off}}\n",
        "lint: {allow: {WL: [subagent:alpha]}}\n",
        "lint: {allow: {WLS: [subagent:alpha]}}\n",
    ]
    .into_iter()
    .enumerate()
    {
        fixture.manifest(&format!("{hosts}{lint}"));
        let run = fixture.run("lint", &[]);
        assert!(!run.ok, "{lint}: {}", run.all());
        assert_main_agent_error(&run.stderr, "alpha");

        let version = format!("Version {}.", index + 1);
        fixture.prompt(SKILL, "review", "", &version);
        let build = fixture.run_build("dist", &["--sourcemap"]);
        assert!(!build.ok, "{lint}: {}", build.all());
        assert_main_agent_error(&build.stderr, "alpha");
        assert_eq!(
            tree(&fixture.built_path("dist", "antigravity")),
            before,
            "{lint}"
        );
        assert_eq!(fixture.bytes("dist", ANTIGRAVITY_SIDECAR), map, "{lint}");
        assert!(fixture.read("dist", PI_SKILL).contains(&version), "{lint}");
    }
}

#[test]
fn malformed_main_agent_withholds_antigravity_output_and_still_builds_pi() {
    let fixture = Fixture::new(
        "main-agent-withhold",
        "targets: {supported: [antigravity, pi]}\n",
    );
    fixture.agent("alpha", "A.", "", ALPHA_BODY);
    fixture.prompt(SKILL, "review", "", "Version 0.");
    fixture.build("dist").arg("--sourcemap").assert().success();
    let before = tree(&fixture.built_path("dist", "antigravity"));
    let map = fixture.bytes("dist", ANTIGRAVITY_SIDECAR);

    for (index, value) in MALFORMED_MAIN_AGENT.into_iter().enumerate() {
        fixture.agent("alpha", "A.", &format!("main_agent: {value}\n"), ALPHA_BODY);
        let version = format!("Version {}.", index + 1);
        fixture.prompt(SKILL, "review", "", &version);
        let build = fixture.run_build("dist", &["--sourcemap"]);
        assert!(!build.ok, "{value}: {}", build.stderr);
        assert_main_agent_error(&build.stderr, "alpha");
        assert_eq!(
            tree(&fixture.built_path("dist", "antigravity")),
            before,
            "{value}"
        );
        assert_eq!(fixture.bytes("dist", ANTIGRAVITY_SIDECAR), map, "{value}");
        assert!(fixture.read("dist", PI_SKILL).contains(&version), "{value}");
    }
}

#[test]
fn malformed_main_agent_preview_prints_no_body_and_tokens_keep_valid_rows() {
    let fixture = Fixture::new("main-agent-preview-tokens", CLAUDE_AND_ANTIGRAVITY);
    fixture.agent("beta", "B.", "main_agent: true\n", "Beta body.");
    for value in MALFORMED_MAIN_AGENT {
        fixture.agent("alpha", "A.", &format!("main_agent: {value}\n"), ALPHA_BODY);

        let preview = fixture.run("preview", &["--target", "antigravity"]);
        assert!(!preview.ok, "{value}: {}", preview.all());
        assert_main_agent_error(&preview.stderr, "alpha");
        assert!(!preview.stdout.contains(ALPHA_BODY), "{}", preview.stdout);

        let tokens = fixture.run("tokens", &[]);
        assert!(!tokens.ok, "{value}: {}", tokens.all());
        assert_main_agent_error(&tokens.all(), "alpha");
        let antigravity = token_rows(&tokens.stdout, "antigravity");
        assert!(!antigravity.contains("  alpha (subagent)"), "{antigravity}");
        assert!(antigravity.contains("  beta (subagent)"), "{antigravity}");
        let claude = token_rows(&tokens.stdout, "claude-code");
        assert!(
            claude.contains("  alpha (subagent)") && claude.contains("  beta (subagent)"),
            "{claude}"
        );
    }
}

#[test]
fn main_agent_outside_every_antigravity_placement_reports_one_scoped_finding() {
    let source = Path::new("agents").join("alpha.md");
    for (index, (settings, artifact_targets)) in [
        ("targets: {supported: [claude-code, codex]}\n", ""),
        (
            "targets: {supported: [claude-code, codex, antigravity]}\n",
            "targets: {supported: [claude-code, codex]}\n",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        // Malformed values are not type errors where no Antigravity placement can read them.
        for (case, value) in ["true", "false", "\"true\"", "1"].into_iter().enumerate() {
            let fixture = Fixture::new(&format!("main-agent-scope-{index}-{case}"), settings);
            // Codex cannot emit `readonly`, but `false` is unset under the global is_set rule.
            fixture.agent(
                "alpha",
                "A.",
                &format!("main_agent: {value}\nreadonly: false\n{artifact_targets}"),
                "A.",
            );
            let lint = fixture.run("lint", &[]);
            assert!(lint.ok, "{value}: {}", lint.all());
            let findings = main_agent_field_findings(&lint.stderr);
            assert_eq!(findings.len(), 1, "{value}: {}", lint.stderr);
            assert!(
                findings[0].starts_with("warning[WLC003 ")
                    && findings[0].contains("alpha")
                    && findings[0].contains("antigravity")
                    && findings[0].contains(source.to_str().unwrap()),
                "{value}: {}",
                lint.stderr
            );
            assert!(
                !lint.stderr.contains("readonly"),
                "{value}: {}",
                lint.stderr
            );
            assert!(error_lines(&lint.all(), "WLS015").is_empty(), "{value}");

            let build = fixture.run_build("dist", &[]);
            assert!(build.ok, "{value}: {}", build.all());
            assert!(error_lines(&build.all(), "WLS015").is_empty(), "{value}");
        }
    }
}

#[test]
fn main_agent_with_an_eligible_antigravity_host_has_no_field_findings() {
    let fixture = Fixture::new("main-agent-eligible", CLAUDE_AND_ANTIGRAVITY);
    for value in ["true", "false"] {
        fixture.agent("alpha", "A.", &format!("main_agent: {value}\n"), "A.");
        let lint = fixture.run("lint", &[]);
        assert!(lint.ok, "{}", lint.all());
        assert!(
            main_agent_field_findings(&lint.stderr).is_empty(),
            "{}",
            lint.stderr
        );
        for command in ["preview", "build"] {
            let run = fixture.run(command, &["--target", "claude-code"]);
            assert!(run.ok, "{command}: {}", run.all());
            assert!(
                !run.stderr.contains("main_agent"),
                "{command}: {}",
                run.stderr
            );
        }
    }
}

#[test]
fn antigravity_restrictions_are_a_mandatory_error_naming_the_authored_leaf() {
    let fixture = Fixture::new("restriction-leaves", &format!("{ANTIGRAVITY}{PARAMS}"));
    for (fields, leaves) in RESTRICTIONS {
        assert_restriction_error(&fixture, fields, leaves);
    }
    for (fields, leaf) in override_restrictions() {
        assert_restriction_error(&fixture, &fields, &[&leaf]);
    }
}

#[test]
fn wrong_shape_restrictions_the_loader_rejects_keep_their_source_load_error() {
    let source = Path::new("agents").join("alpha.md");
    let invalid = format!("invalid frontmatter in {}", source.display());
    let fixture = Fixture::new("restriction-shapes", CLAUDE_AND_ANTIGRAVITY);
    for (fields, key, expected) in LOADER_REJECTED_SHAPES {
        fixture.agent("alpha", "A.", fields, "A.");
        for command in ["lint", "build", "preview", "tokens"] {
            let run = fixture.run(command, &[]);
            assert!(!run.ok, "{command} {fields}: {}", run.all());
            assert!(
                run.stderr.contains(&invalid)
                    && run.stderr.contains(&format!("{key}: invalid type"))
                    && run.stderr.contains(expected),
                "{command} {fields}: {}",
                run.stderr
            );
            assert!(
                error_lines(&run.all(), "WLC018").is_empty(),
                "{}",
                run.all()
            );
        }
    }
}

#[test]
fn antigravity_restriction_stays_an_error_under_any_wlc003_setting() {
    let fixture = Fixture::new("restriction-config", ANTIGRAVITY);
    fixture.agent("alpha", "A.", "tools: [Read]\n", "A.");
    for lint in [
        "lint: {rules: {WLC003: off}}\n",
        "lint: {rules: {WLC003: warn}}\n",
        "lint: {allow: {WLC003: [subagent:alpha]}}\n",
        "lint: {rules: {WLC: off}}\n",
        "lint: {rules: {WL: off}}\n",
    ] {
        fixture.manifest(&format!("{ANTIGRAVITY}{lint}"));
        let run = fixture.run("lint", &[]);
        assert!(!run.ok, "{lint}: {}", run.all());
        assert_error(&run.stderr, "WLC018", &["alpha", "antigravity", "tools"]);
    }
}

#[test]
fn antigravity_restriction_withholds_the_host_while_other_hosts_and_valid_rows_continue() {
    for (index, lint) in [
        "",
        "lint: {rules: {WLC003: off}}\n",
        "lint: {rules: {WLC003: error}}\n",
    ]
    .into_iter()
    .enumerate()
    {
        let fixture = Fixture::new(
            &format!("restriction-commands-{index}"),
            &format!("targets: {{supported: [claude-code, antigravity, pi]}}\n{PARAMS}{lint}"),
        );
        assert_restriction_withholds_antigravity(&fixture, lint);
    }
}
