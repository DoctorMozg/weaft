use super::*;
use crate::support::weaft;

/// The whitespace-separated cells of the first row in `text` that starts with `prefix`.
fn words<'a>(prefix: &str, text: &'a str) -> Vec<&'a str> {
    text.lines()
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("no {prefix:?} row:\n{text}"))
        .split_whitespace()
        .collect()
}

fn assert_metadata_guard_paths(
    target: &dyn weaft_targets::Target,
    agent: &weaft_core::ir::Artifact,
    view: &weaft_core::pipeline::overrides::OverrideView,
    paths: &[&str],
) {
    let findings = target.preflight(agent, view);
    assert_eq!(findings.len(), paths.len(), "{findings:?}");
    for path in paths {
        assert_eq!(
            findings
                .iter()
                .filter(|finding| {
                    finding.rule().code() == "WLC018"
                        && finding.message.contains(&format!("`{path}`"))
                })
                .count(),
            1,
            "{findings:?}"
        );
    }
    assert!(target.validate_artifact(agent, view).is_err());
}

const MALFORMED_GUARD_PATHS: [&str; 6] = [
    "targets.antigravity",
    "targets.antigravity.when",
    "targets.antigravity.when.fast",
    "targets.antigravity.when.fast.when",
    "targets.antigravity.when.fast.tools",
    "targets.antigravity.when.slow",
];

fn assert_malformed_guard_hooks(fixture: &Fixture) {
    let project = weaft_core::parse::load_project(&fixture.0).unwrap();
    let target = weaft_targets::target_by_id("antigravity").unwrap();
    let findings = target.preflight(
        &project.artifacts[0],
        &weaft_core::pipeline::overrides::OverrideView::empty(),
    );
    assert_eq!(
        findings.len(),
        MALFORMED_GUARD_PATHS.len() + 1,
        "{findings:?}"
    );
    assert!(
        target
            .validate_artifact(
                &project.artifacts[0],
                &weaft_core::pipeline::overrides::OverrideView::empty()
            )
            .is_err()
    );
}

#[test]
fn unrestricted_antigravity_agents_with_description_and_model_metadata_compile() {
    let fixture = Fixture::new("restriction-metadata", &format!("{ANTIGRAVITY}{PARAMS}"));
    fixture.agent(
        "alpha",
        "A.",
        "model: sonnet\ntargets:\n  antigravity:\n    description: Native alpha.\n    when:\n      fast:\n        description: Fast alpha.\n      slow:\n        model: gemini-3-flash\n",
        PARAM_USE_BODY,
    );
    fixture.build("dist").assert().success();
    let agent = fixture.read("dist", &antigravity_agent("alpha"));
    assert_eq!(field(&agent, "description"), Some("Fast alpha."), "{agent}");
    // ANTIGRAVITY_MODEL_ALIASES maps the canonical `sonnet` to `inherit`.
    assert_eq!(field(&agent, "model"), Some("inherit"), "{agent}");
    for command in ["lint", "preview", "tokens"] {
        let run = fixture.run(command, &[]);
        assert!(run.ok, "{command}: {}", run.all());
        assert!(
            error_lines(&run.all(), "WLC018").is_empty(),
            "{}",
            run.all()
        );
    }

    // The selected non-native override drops `model` with its WLC017 value diagnostic.
    let slow = fixture.run_build("slow", &["--param", "slow=true"]);
    assert!(slow.ok, "{}", slow.all());
    let agent = fixture.read("slow", &antigravity_agent("alpha"));
    assert_eq!(field(&agent, "model"), None, "{agent}");
    assert!(
        slow.stderr
            .lines()
            .any(|line| line.starts_with("warning[WLC017 ")
                && line.contains("targets.antigravity.when.slow.model")
                && line.contains("alpha")),
        "{}",
        slow.stderr
    );
}

#[test]
fn pi_restriction_lint_keeps_its_configurable_adapter() {
    let fixture = Fixture::new("pi-adapter", &format!("{PI_EXT}{PARAMS}"));
    for (fields, fragment) in [
        ("readonly: true\ntools: [Read, Bash]\n", "Bash"),
        (
            "targets:\n  pi:\n    when:\n      slow:\n        description: Slow.\n",
            "targets.pi",
        ),
    ] {
        fixture.agent("reviewer", "Reviews files.", fields, PARAM_USE_BODY);
        let lint = fixture.run("lint", &[]);
        assert!(!lint.ok, "{fields}: {}", lint.all());
        assert_error(&lint.stderr, "WLC003", &["pi", "reviewer", fragment]);
        assert!(
            error_lines(&lint.stderr, "WLC018").is_empty(),
            "{}",
            lint.stderr
        );
    }

    fixture.manifest(&format!(
        "{PI_EXT}{PARAMS}lint: {{rules: {{WLC003: warn}}}}\n"
    ));
    fixture.agent(
        "reviewer",
        "Reviews files.",
        "readonly: true\ntools: [Read, Bash]\n",
        PARAM_USE_BODY,
    );
    let lint = fixture.run("lint", &[]);
    assert!(lint.ok, "{}", lint.all());
    assert!(
        lint.stderr
            .lines()
            .any(|line| line.starts_with("warning[WLC003 ") && line.contains("Bash")),
        "{}",
        lint.stderr
    );
}

#[test]
fn targets_keeps_antigravity_agent_tools_unsupported_and_packaged_agents_dropped() {
    let output = weaft().arg("targets").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stdout = stdout.as_ref();
    let header = words("ID ", stdout);
    let tools = header.iter().position(|cell| *cell == "TOOLS").unwrap();
    // Antigravity's SUBAGENTS cell "yes (invoke_subagent)" splits into two words.
    assert_eq!(words("antigravity ", stdout)[tools + 1], "no", "{stdout}");

    let (_, plugin_scope) = stdout.split_once("plugin-scope disposition").unwrap();
    let hosts = words("KIND ", plugin_scope);
    let antigravity = hosts
        .iter()
        .position(|cell| *cell == "antigravity")
        .unwrap();
    assert_eq!(
        words("subagent ", plugin_scope)[antigravity],
        "drop",
        "{stdout}"
    );
}

#[test]
fn fr4_guard_requires_matching_host_path_and_value_for_metadata() {
    use weaft_core::params;
    use weaft_core::pipeline::overrides;

    let fixture = Fixture::new(
        "metadata-view-identity",
        &format!("{CLAUDE_AND_ANTIGRAVITY}{PARAMS}"),
    );
    fixture.agent(
        "alpha",
        "A.",
        "targets:\n  antigravity: {model: gemini-3-flash, when: {fast: {description: Conditional.}}}\n  claude-code: {model: gemini-3-flash, when: {fast: {description: Conditional.}}}\n",
        "Alpha.",
    );
    fixture.agent("beta", "B.", "", "Beta.");
    fixture.agent(
        "gamma",
        "G.",
        "targets:\n  antigravity: {model: gemini-3-flash, when: {fast: {description: Stale.}, slow: {description: Conditional.}}}\n",
        "Gamma.",
    );
    let project = weaft_core::parse::load_project(&fixture.0).unwrap();
    let agent = &project.artifacts[0];
    let clean = &project.artifacts[1];
    assert_eq!(agent.frontmatter.name, "alpha");
    let target = weaft_targets::target_by_id("antigravity").unwrap();
    for selector in ["false", "true"] {
        let declared = &project.info.parameters;
        let params = params::resolve(declared, &[("fast".into(), selector.into())]).unwrap();
        let matching = overrides::select(agent, "antigravity", declared, &params).unwrap();
        assert!(target.preflight(agent, &matching).is_empty());
        assert!(target.validate_artifact(agent, &matching).is_ok());
        let foreign = overrides::select(agent, "claude-code", declared, &params).unwrap();
        assert!(target.preflight(clean, &foreign).is_empty());
        assert!(target.validate_artifact(clean, &foreign).is_ok());
        for view in [overrides::OverrideView::empty(), foreign] {
            assert_metadata_guard_paths(
                target,
                agent,
                &view,
                &[
                    "targets.antigravity.model",
                    "targets.antigravity.when.fast.description",
                ],
            );
        }
        let stale =
            overrides::select(&project.artifacts[2], "antigravity", declared, &params).unwrap();
        assert_metadata_guard_paths(
            target,
            agent,
            &stale,
            &["targets.antigravity.when.fast.description"],
        );
    }
}

#[test]
fn fr4_guard_coalesces_malformed_positions_across_commands() {
    let fixture = Fixture::new(
        "malformed-conditional-guard",
        &format!("{CLAUDE_AND_ANTIGRAVITY}{PARAMS}lint: {{rules: {{WLC018: off}}}}\n"),
    );
    let fields = "main_agent: 'false'\ntargets:\n  antigravity:\n    1: true\n    2: false\n    when:\n      1: {}\n      2: {}\n      fast: {1: true, 2: false, when: {}, tools: [Read]}\n      slow: false\n";
    fixture.agent("alpha", "A.", fields, ALPHA_BODY);
    fixture.agent(
        "beta",
        "B.",
        "targets: {antigravity: {model: unsupported-fixture-model}}\n",
        "Beta.",
    );
    assert_malformed_guard_hooks(&fixture);
    for command in ["build", "preview", "lint", "tokens"] {
        let args: &[&str] = if command == "preview" {
            &["--target", "antigravity"]
        } else {
            &[]
        };
        let run = fixture.run(command, args);
        let output = run.all();
        assert!(!run.ok, "{command}: {output}");
        let guards = error_lines(&output, "WLC018");
        assert_eq!(
            guards.len(),
            MALFORMED_GUARD_PATHS.len(),
            "{command}: {output}"
        );
        for path in MALFORMED_GUARD_PATHS {
            assert_eq!(
                guards
                    .iter()
                    .filter(|line| line.contains(&format!("`{path}`")))
                    .count(),
                1,
                "{command}: {output}"
            );
        }
        assert_eq!(error_lines(&output, "WLS015").len(), 1, "{output}");
        assert!(output.contains("WLC017"), "{output}");
        assert!(output.contains("WLC016"), "{output}");
        assert!(
            !output.lines().any(|line| line.contains("WLC003")
                && line.contains("targets.antigravity.when.fast.tools")),
            "{output}"
        );
    }
}

#[test]
fn fr4_guard_leaves_readable_metadata_selector_errors_to_selection() {
    for (tag, selector, declaration) in [
        ("undeclared", "missing", ""),
        (
            "non-boolean",
            "text",
            "parameters: {text: {type: string, default: value}}\n",
        ),
    ] {
        let fixture = Fixture::new(tag, &format!("{ANTIGRAVITY}{declaration}"));
        fixture.agent("alpha", "A.", &format!("targets:\n  antigravity: {{description: Direct., when: {{{selector}: {{description: Conditional.}}}}}}\n"), "Alpha.");
        for command in ["build", "preview", "lint", "tokens"] {
            let args: &[&str] = if command == "preview" {
                &["--target", "antigravity"]
            } else {
                &[]
            };
            let run = fixture.run(command, args);
            let output = run.all();
            assert!(!run.ok, "{command}: {output}");
            assert_eq!(error_lines(&output, "WLC016").len(), 1, "{output}");
            assert!(error_lines(&output, "WLC018").is_empty(), "{output}");
        }
    }
}
