use super::*;

const PI: &str = "targets: {supported: [pi]}\n";

fn assert_malformed_host_override(tag: &str, block: &str) {
    let fixture = Fixture::new(tag, "targets: {supported: [claude-code, codex]}\n");
    fixture.prompt(
        REVIEWER,
        "reviewer",
        &format!("targets:\n  claude-code: {block}\n  codex: {{description: Codex reviewer.}}\n"),
        "Review files.",
    );

    let codex = fixture.run_build("codex-only", &["--target", "codex"]);
    assert!(
        codex.ok && !codex.stderr.contains("WLC016"),
        "{}",
        codex.all()
    );
    let codex_agent = "codex/.codex/agents/reviewer.toml";
    assert!(
        fixture
            .read("codex-only", codex_agent)
            .contains("Codex reviewer.")
    );

    let build = fixture.run_build("dist", &[]);
    let preview = fixture.run("preview", &["--target", "claude-code"]);
    let lint = fixture.run("lint", &[]);
    for (command, result) in [("build", build), ("preview", preview), ("lint", lint)] {
        let output = result.all().replace('\\', "/");
        assert!(!result.ok, "{command} {block}: {output}");
        let stderr = result.stderr.replace('\\', "/");
        let findings = error_lines(&stderr, "WLC016");
        assert_eq!(findings.len(), 1, "{command} {block}: {output}");
        for fragment in ["targets.claude-code", "reviewer → claude-code", REVIEWER] {
            assert!(findings[0].contains(fragment), "{command}: {output}");
        }
        if command == "preview" {
            assert!(result.stdout.is_empty(), "{command}: {output}");
        } else {
            assert!(
                !result.stdout.contains("Review files."),
                "{command}: {output}"
            );
        }
    }
    assert!(
        !fixture
            .built_path("dist", "claude-code/agents/reviewer.md")
            .exists()
    );
    assert_eq!(
        fixture.bytes("dist", codex_agent),
        fixture.bytes("codex-only", codex_agent)
    );
}

#[test]
fn a_scalar_host_override_block_is_rejected() {
    assert_malformed_host_override("scalar-host-block", "typo");
}

#[test]
fn a_sequence_host_override_block_is_rejected() {
    assert_malformed_host_override("list-host-block", "[typo]");
}

#[test]
fn an_explicit_null_host_override_block_is_rejected() {
    assert_malformed_host_override("null-host-block", "null");
}

#[test]
fn a_non_string_direct_host_override_key_is_rejected() {
    assert_malformed_host_override("boolean-host-key", "{true: typo}");
}

#[test]
fn absent_and_empty_host_override_blocks_emit_the_same_agent() {
    let fixture = Fixture::new(
        "optional-host-block",
        "targets: {supported: [claude-code]}\n",
    );
    for (out, fields) in [("absent", ""), ("empty", "targets: {claude-code: {}}\n")] {
        fixture.prompt(REVIEWER, "reviewer", fields, "Review files.");
        let build = fixture.run_build(out, &[]);
        assert!(
            build.ok && !build.stderr.contains("WLC016"),
            "{}",
            build.all()
        );
        let lint = fixture.run("lint", &[]);
        assert!(lint.ok && !lint.stderr.contains("WLC016"), "{}", lint.all());
    }
    let agent = "claude-code/agents/reviewer.md";
    assert_eq!(
        fixture.bytes("absent", agent),
        fixture.bytes("empty", agent)
    );
}

#[test]
fn antigravity_emits_modular_rules_skills_and_subagents() {
    let fixture = Fixture::new("antigravity", ANTIGRAVITY);
    fixture.prompt(SKILL, "review", "", DISPATCH);
    fixture.prompt(REVIEWER, "reviewer", "", "Review files.");
    fixture.prompt("instructions/first.md", "first", "", "First rule.");
    fixture.prompt("instructions/second.md", "second", "", "Second rule.");
    let asset = b"\0\xff\r\n";
    fixture.write("assets/references/fixture.bin", asset);

    fixture.build("dist").arg("--sourcemap").assert().success();
    for (name, text) in [("first", "First rule."), ("second", "Second rule.")] {
        let rule = fixture.read("dist", &format!("antigravity/.agents/rules/{name}.md"));
        assert_eq!(field(&rule, "trigger"), Some("always_on"), "{rule}");
        assert!(field(&rule, "name").is_none(), "{rule}");
        assert!(rule.contains(text), "{rule}");
    }
    for path in ["AGENTS.md", "GEMINI.md"] {
        assert!(!fixture.built_path("dist/antigravity", path).exists());
    }
    let skill_path = "antigravity/.agents/skills/review/SKILL.md";
    let skill = fixture.read("dist", skill_path);
    assert_eq!(field(&skill, "name"), Some("review"), "{skill}");
    assert_eq!(
        field(&skill, "description"),
        Some("Reviews files."),
        "{skill}"
    );
    assert!(skill.contains("Use invoke_subagent for review."), "{skill}");
    assert_eq!(
        fs::read(fixture.built_path(
            "dist/antigravity/.agents/skills/review",
            "references/fixture.bin"
        ))
        .unwrap(),
        asset
    );
    let agent = fixture.read("dist", ANTIGRAVITY_AGENT);
    assert_eq!(field(&agent, "name"), Some("reviewer"), "{agent}");
    assert_eq!(field(&agent, "subagent"), Some("true"), "{agent}");
    assert_eq!(field(&agent, "mainAgent"), Some("false"), "{agent}");

    fixture.build("again").arg("--sourcemap").assert().success();
    assert_eq!(skill, fixture.read("again", skill_path));
    let sidecar = ".weaft/antigravity.sourcemap.json";
    let map = fixture.read("dist", sidecar);
    assert_eq!(map, fixture.read("again", sidecar));
    let map: Value = serde_json::from_str(&map).unwrap();
    let files = map["files"].as_array().unwrap();
    assert_eq!(files.len(), 4, "{map}");
    assert!(
        files.iter().any(|file| {
            file["path"] == ".agents/skills/review/SKILL.md"
                && file["sources"][0]["source_path"] == SKILL
                && file["fnv1a64"] == fnv1a64_hex(skill.as_bytes())
        }),
        "{map}"
    );
}

#[test]
fn antigravity_rule_budget_applies_to_framed_utf8_bytes_in_all_validation_commands() {
    let fixture = Fixture::new("byte-limit", ANTIGRAVITY);
    let path = "instructions/boundary.md";
    let emitted = "antigravity/.agents/rules/boundary.md";
    fixture.prompt(path, "boundary", "", "x");
    fixture.build("sample").assert().success();
    let prefix = fixture.read("sample", emitted).len() - 1;

    let body_bytes = 24_000 - prefix;
    let mut body = "é".repeat(body_bytes / 2);
    if body_bytes % 2 == 1 {
        body.push('x');
    }
    fixture.prompt(path, "boundary", "", &body);
    fixture.build("exact").assert().success();
    assert_eq!(fixture.read("exact", emitted).len(), 24_000);
    fixture.cmd("preview").assert().success();
    fixture.cmd("lint").assert().success();

    body.push('x');
    fixture.prompt(path, "boundary", "", &body);
    for command in ["build", "preview", "lint"] {
        fixture.cmd(command).assert().failure().stderr(
            predicate::str::contains("24001")
                .and(predicate::str::contains("24000"))
                .and(predicate::str::contains("boundary")),
        );
    }
}

#[test]
fn pi_base_and_opt_in_select_matching_render_and_placement_across_commands() {
    let fixture = Fixture::new("pi", PI);
    fixture.prompt(SKILL, "review", "", DISPATCH);
    fixture.prompt(REVIEWER, "reviewer", "", "Review files.");
    fixture.write("assets/references/guide.md", "Guide.\n");

    for (variant, settings, fragment, enabled) in [
        ("base", PI, "Review in this session.", false),
        ("extension", PI_EXT, "Use subagent for review.", true),
    ] {
        fixture.manifest(settings);
        fixture.build(variant).arg("--sourcemap").assert().success();
        assert!(fixture.read(variant, PI_SKILL).contains(fragment));
        assert_eq!(fixture.built_path(variant, PI_AGENT).is_file(), enabled);
        assert_eq!(
            fixture.read(variant, "pi/.pi/skills/review/references/guide.md"),
            "Guide.\n"
        );
        let preview = fixture.cmd("preview").assert().success();
        let preview = String::from_utf8_lossy(&preview.get_output().stdout);
        assert!(preview.contains(fragment), "{preview}");
        assert_eq!(
            preview.contains(".pi/agents/reviewer.md"),
            enabled,
            "{preview}"
        );

        let tokens = fixture.cmd("tokens").assert().success();
        let tokens = String::from_utf8_lossy(&tokens.get_output().stdout);
        assert!(tokens.contains("(pi)"), "{tokens}");
        assert!(tokens.contains("  review:"), "{tokens}");
        assert_eq!(tokens.contains("reviewer (subagent)"), enabled, "{tokens}");

        let lint = fixture.cmd("lint").assert().success();
        let stderr = String::from_utf8_lossy(&lint.get_output().stderr);
        assert_eq!(
            stderr.contains("reviewer") && stderr.contains("dropped"),
            !enabled,
            "{stderr}"
        );
    }
}

#[test]
fn pi_unknown_extension_is_a_manifest_error_in_each_command() {
    let fixture = Fixture::new(
        "pi-option",
        "targets: {pi: {subagents: pi-subagents-0.91.0}}\n",
    );
    for command in ["build", "preview", "lint", "tokens"] {
        fixture
            .cmd(command)
            .assert()
            .failure()
            .stderr(predicate::str::contains("subagents").and(predicate::str::contains("0.91.0")));
    }
    assert!(!fixture.0.join("dist").exists());
}

#[test]
fn pi_dispatch_follows_the_subagent_extension() {
    for (tag, settings, expected) in [
        (
            "pi-dispatch-base",
            PI,
            "Subagent dispatch is unavailable on pi.",
        ),
        (
            "pi-dispatch-extension",
            PI_EXT,
            "Use `subagent` to delegate the task to the `reviewer` subagent.",
        ),
    ] {
        let fixture = Fixture::new(tag, settings);
        fixture.prompt(REVIEWER, "reviewer", "", "Review files.");
        fixture.prompt(SKILL, "review", "", "{{ dispatch(\"reviewer\") }}");
        fixture.build("dist").assert().success();
        let skill = fixture.read("dist", PI_SKILL);
        assert!(skill.contains(expected), "{tag}: {skill}");
    }
}

#[test]
fn unknown_manifest_keys_fail_in_each_command() {
    let fixture = Fixture::new("manifest-key", "parameter: {tone: {type: string}}\n");
    fixture.prompt(SKILL, "review", "", "Review files.");
    for command in ["build", "preview", "lint", "tokens"] {
        fixture.cmd(command).assert().failure().stderr(
            predicate::str::contains("unknown field `parameter`")
                .and(predicate::str::contains("`parameters`")),
        );
    }
    assert!(!fixture.0.join("dist").exists());
}

#[test]
fn unknown_manifest_key_is_reported_next_to_a_malformed_lint_block() {
    let fixture = Fixture::new("manifest-key-lint", "lint: {a: 1, a: 2}\nparameter: {}\n");
    fixture
        .cmd("lint")
        .assert()
        .failure()
        .stderr(predicate::str::contains("unknown field `parameter`"));
}

#[test]
fn unknown_artifact_targets_fail_before_output() {
    let typo = "targets: {supported: [claude-code, cursr]}\n";
    let flat = Fixture::new("artifact-target", "");
    flat.prompt(SKILL, "review", typo, "Review files.");
    let collection = Fixture::new("plugin-artifact-target", "plugins_dir: plugins\n");
    collection.prompt(
        "plugins/tools/skills/review/SKILL.md",
        "review",
        typo,
        "Review files.",
    );
    for fixture in [&flat, &collection] {
        for command in ["build", "preview", "tokens"] {
            for selection in [&[][..], &["--target", "claude-code"]] {
                fixture
                    .cmd(command)
                    .args(selection)
                    .assert()
                    .failure()
                    .stderr(
                        predicate::str::contains("unknown target: cursr")
                            .and(predicate::str::contains("skill `review`"))
                            .and(predicate::str::contains("known targets: claude-code")),
                    );
            }
        }
        fixture
            .cmd("lint")
            .assert()
            .failure()
            .stderr(predicate::str::contains("WLF002").and(predicate::str::contains("cursr")));
        assert!(!fixture.0.join("dist").exists());
    }
}
