use super::*;

const AGENT_HOSTS: &str = "targets: {supported: [claude-code, codex, opencode, antigravity]}\n";

/// Lint names the failed template with WLT001; build reports the same render failure without a code.
fn assert_render_failure(command: &str, stderr: &str, name: &str) {
    if command == "lint" {
        assert_error(stderr, "WLT001", &[name]);
    } else {
        assert!(
            stderr
                .lines()
                .any(|line| line.contains("template render failed") && line.contains(name)),
            "{command}: {stderr}"
        );
    }
}

/// Parse an emitted agent's frontmatter with the compiler's own YAML reader.
fn emitted_meta(name: &str, contents: &str) -> weaft_core::ir::ArtifactMeta {
    let scratch = tempfile::tempdir().unwrap();
    fs::write(scratch.path().join("weaft.yaml"), ROOT).unwrap();
    fs::create_dir(scratch.path().join("agents")).unwrap();
    fs::write(scratch.path().join(format!("agents/{name}.md")), contents).unwrap();
    let project = weaft_core::parse::load_project(scratch.path()).unwrap();
    project.artifacts.into_iter().next().unwrap().frontmatter
}

const MAIN_AGENT_CASES: [(&str, &str, &str, bool); 3] = [
    ("absent", "Invoked directly by users.", "", false),
    (
        "explicit-false",
        "Invoked directly by users.",
        "main_agent: false\n",
        false,
    ),
    (
        "explicit-true",
        "Pipeline-only. Do not dispatch standalone.",
        "main_agent: true\n",
        true,
    ),
];

#[test]
fn pi_uses_literal_description_framing_supported_by_the_extension() {
    let fixture = Fixture::new("pi-description", PI_EXT);
    for (source, expected) in [
        (
            "'Review Alice''s files: read-only.'",
            "  Review Alice's files: read-only.",
        ),
        (
            "|+\n    First line.\n\n    Second line.\n",
            "  First line.\n\n  Second line.",
        ),
        (
            "|2-\n    First line.\n  Second line.",
            "  First line.\n  Second line.",
        ),
    ] {
        fixture.write(
            REVIEWER,
            format!("---\nname: reviewer\ndescription: {source}\n---\nReview files.\n"),
        );
        fixture.build("dist").assert().success();
        let agent = fixture.read("dist", PI_AGENT);
        assert!(
            agent.contains(&format!("description: |-\n{expected}\n")),
            "{agent}"
        );
    }
}

#[test]
fn pi_rejects_reserved_adapter_names_and_blank_descriptions() {
    let fixture = Fixture::new("pi-undiscoverable", PI_EXT);
    for name in ["claude-code", "codex-exec", "cursor-agent"] {
        fixture.prompt(REVIEWER, name, "", "Review files.");
        fixture
            .build("dist")
            .assert()
            .failure()
            .stderr(predicate::str::contains(name).and(predicate::str::contains("reserved")));
        assert!(
            !fixture
                .built_path("dist", &format!("pi/.pi/agents/{name}.md"))
                .exists()
        );
    }
    fixture.write(
        REVIEWER,
        "---\nname: reviewer\ndescription: '  '\n---\nReview files.\n",
    );
    fixture.build("dist").assert().failure().stderr(
        predicate::str::contains("reviewer").and(predicate::str::contains("nonempty description")),
    );
    assert!(!fixture.built_path("dist", PI_AGENT).exists());
}

#[test]
fn antigravity_main_agent_follows_the_boolean_source_flag_and_defaults_to_false() {
    let fixture = Fixture::new("main-agent-values", AGENT_HOSTS);
    for (name, description, flag, _) in MAIN_AGENT_CASES {
        fixture.agent(name, description, flag, "Review files.");
    }

    fixture.build("dist").assert().success();
    for (name, _, _, expected) in MAIN_AGENT_CASES {
        let agent = fixture.read("dist", &antigravity_agent(name));
        let meta = emitted_meta(name, &agent);
        let flag = |key: &str| {
            let value = meta.fields.get(key)?;
            value.as_bool()
        };
        assert_eq!(flag("mainAgent"), Some(expected), "{agent}");
        assert_eq!(flag("subagent"), Some(true), "{agent}");
        assert!(!meta.fields.contains_key("main_agent"), "{agent}");
    }
    let lint = fixture.run("lint", &[]);
    assert!(lint.ok, "{}", lint.all());
    assert!(
        !lint.all().contains("main_agent") && !lint.all().contains("mainAgent"),
        "{}",
        lint.all()
    );
}

#[test]
fn main_agent_leaves_claude_codex_and_opencode_output_unchanged() {
    let fixture = Fixture::new("main-agent-neighbors", AGENT_HOSTS);
    for (flagged, out) in [(true, "flagged"), (false, "plain")] {
        for (name, description, flag, _) in MAIN_AGENT_CASES {
            let flag = if flagged { flag } else { "" };
            fixture.agent(name, description, flag, "Review files.");
        }
        fixture.build(out).assert().success();
    }
    for host in ["claude-code", "codex", "opencode"] {
        let flagged = tree(&fixture.built_path("flagged", host));
        assert!(!flagged.is_empty(), "{host} emitted nothing");
        assert_eq!(flagged, tree(&fixture.built_path("plain", host)), "{host}");
        for (path, bytes) in &flagged {
            let text = String::from_utf8_lossy(bytes);
            assert!(
                !text.contains("mainAgent") && !text.contains("main_agent"),
                "{host}/{path}: {text}"
            );
        }
    }
}

#[test]
fn malformed_main_agent_is_a_typed_lint_error() {
    let fixture = Fixture::new("main-agent-malformed-lint", CLAUDE_AND_ANTIGRAVITY);
    for value in MALFORMED_MAIN_AGENT {
        fixture.agent("alpha", "A.", &format!("main_agent: {value}\n"), "A.");
        let lint = fixture.run("lint", &[]);
        assert!(!lint.ok, "{value}: {}", lint.all());
        assert_main_agent_error(&lint.stderr, "alpha");
        assert!(
            !lint
                .stderr
                .lines()
                .any(|line| line.contains("WLC005") && line.contains("main_agent")),
            "{value}: {}",
            lint.stderr
        );
    }
}

#[test]
fn every_malformed_main_agent_on_the_host_is_reported_around_a_render_error() {
    // Name order puts the render failure between the two malformed flags.
    let fixture = Fixture::new(
        "main-agent-every",
        "targets: {supported: [antigravity, pi], pi: {subagents: pi-subagents-0.90.0}}\n",
    );
    fixture.agent("alpha", "A.", "main_agent: null\n", ALPHA_BODY);
    fixture.agent(
        "broken",
        "Broken.",
        "",
        "{% if host.id == \"antigravity\" %}{{ host.nope }}{% endif %}Middle body.",
    );
    fixture.agent("omega", "O.", "main_agent: [true]\n", "Omega body.");
    fixture.agent("zeta", "Z.", "", "Zeta body.");
    for (command, args) in [
        ("lint", &[][..]),
        ("build", &[]),
        ("preview", &["--target", "antigravity"]),
        ("tokens", &[]),
    ] {
        let run = fixture.run(command, args);
        assert!(!run.ok, "{command}: {}", run.all());
        assert_eq!(
            error_lines(&run.stderr, "WLS015").len(),
            2,
            "{command}: {}",
            run.stderr
        );
        for name in ["alpha", "omega"] {
            assert_main_agent_error(&run.stderr, name);
        }
        assert!(
            !run.stdout.contains(ALPHA_BODY),
            "{command}: {}",
            run.stdout
        );
        if command == "tokens" {
            assert_render_failure(command, &run.stderr, "broken");
            let antigravity = token_rows(&run.stdout, "antigravity");
            assert!(antigravity.contains("zeta (subagent)"), "{}", run.stdout);
            let pi = token_rows(&run.stdout, "pi");
            for name in ["alpha", "broken", "omega"] {
                assert!(!antigravity.contains(name), "{}", run.stdout);
            }
            for name in ["alpha", "broken", "omega", "zeta"] {
                assert!(pi.contains(&format!("{name} (subagent)")), "{}", run.stdout);
            }
        }
    }
    assert!(!fixture.built_path("dist", "antigravity").exists());
}

#[test]
fn malformed_main_agent_is_reported_beside_an_earlier_render_error_in_either_order() {
    for (index, (broken, flagged)) in [("alpha", "omega"), ("omega", "alpha")]
        .into_iter()
        .enumerate()
    {
        let fixture = Fixture::new(&format!("main-agent-render-{index}"), ANTIGRAVITY);
        fixture.agent(broken, "Broken.", "", "{{ host.nope }}");
        fixture.agent(flagged, "Flagged.", "main_agent: \"true\"\n", "Flagged.");
        for command in ["lint", "build"] {
            let run = fixture.run(command, &[]);
            assert!(!run.ok, "{command}: {}", run.all());
            assert_main_agent_error(&run.stderr, flagged);
            assert_render_failure(command, &run.stderr, broken);
        }
    }
}

#[test]
fn malformed_main_agent_is_reported_beside_an_independent_restriction_in_either_order() {
    for (index, (restricted, flagged)) in [("alpha", "omega"), ("omega", "alpha")]
        .into_iter()
        .enumerate()
    {
        let fixture = Fixture::new(&format!("main-agent-restriction-{index}"), ANTIGRAVITY);
        fixture.agent(restricted, "Restricted.", "tools: [Read]\n", "Restricted.");
        fixture.agent(flagged, "Flagged.", "main_agent: [true]\n", "Flagged.");
        for command in ["lint", "build"] {
            let run = fixture.run(command, &[]);
            assert!(!run.ok, "{command}: {}", run.all());
            assert_main_agent_error(&run.stderr, flagged);
            assert_error(&run.stderr, "WLC018", &[restricted, "antigravity", "tools"]);
        }
    }
}

/// An invalid override withholds the agent but cannot hide the guards that need no selected
/// value: the flag type, the top-level restriction and an unadmitted key (ADR-0035 D2).
#[test]
fn independent_guards_survive_an_invalid_override_on_the_same_agent() {
    let fixture = Fixture::new("guard-after-override", ANTIGRAVITY);
    fixture.agent(
        "alpha",
        "A.",
        "main_agent: null\ntools: [Read]\ntargets:\n  antigravity: {description: \"\", inherit_mcp: false}\n",
        ALPHA_BODY,
    );
    for (command, args) in [
        ("lint", &[][..]),
        ("build", &[]),
        ("preview", &["--target", "antigravity"]),
        ("tokens", &[]),
        (
            "build",
            &["--out", "zip", "--target", "antigravity", "--zip"],
        ),
    ] {
        let run = fixture.run(command, args);
        assert!(!run.ok, "{command} {args:?}: {}", run.all());
        let source = Path::new("agents").join("alpha.md");
        let context = &["alpha", "antigravity", source.to_str().unwrap()];
        let error = |rule: &str, leaf: &str| {
            let mut fragments = context.to_vec();
            fragments.push(leaf);
            assert_error(&run.stderr, rule, &fragments);
        };
        error("WLC016", "targets.antigravity.description");
        error("WLC018", "authored `tools` restriction");
        error("WLC018", "targets.antigravity.inherit_mcp");
        assert_main_agent_error(&run.stderr, "alpha");
        assert!(
            !error_lines(&run.stderr, "WLC018")
                .iter()
                .any(|line| line.contains("targets.antigravity.description")),
            "{command}: {}",
            run.stderr
        );
        assert!(
            !run.stdout.contains(ALPHA_BODY),
            "{command}: {}",
            run.stdout
        );
        if command == "tokens" {
            assert!(
                !token_rows(&run.stdout, "antigravity").contains("alpha"),
                "{}",
                run.stdout
            );
        }
    }
    assert!(!fixture.built_path("dist", "antigravity").exists());
    assert!(!fixture.built_path("zip", "antigravity.zip").exists());
}
