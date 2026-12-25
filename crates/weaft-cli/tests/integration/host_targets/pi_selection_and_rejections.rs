use super::*;
use crate::support::weaft;

#[test]
fn antigravity_and_pi_reject_unrepresentable_readonly_tool_constraints() {
    for (tag, settings, host, agent, lint_rule) in [
        (
            "antigravity-restricted",
            ANTIGRAVITY,
            "antigravity",
            ANTIGRAVITY_AGENT,
            "WLC018",
        ),
        ("pi-restricted", PI_EXT, "pi", PI_AGENT, "WLC003"),
    ] {
        let fixture = Fixture::new(tag, settings);
        fixture.prompt(SKILL, "review", "", DISPATCH);
        for tools in ["[Read, Bash]", "[UnrecognizedTool]"] {
            fixture.prompt(
                REVIEWER,
                "reviewer",
                &format!("readonly: true\ntools: {tools}\n"),
                "Review files.",
            );
            for command in ["build", "preview", "lint"] {
                let run = fixture.run(command, &[]);
                assert!(!run.ok, "{command}: {}", run.all());
                assert!(
                    run.stderr.contains(host) && run.stderr.contains("reviewer"),
                    "{command}: {}",
                    run.stderr
                );
                if command == "lint" {
                    assert_error(&run.stderr, lint_rule, &["reviewer"]);
                }
            }
            assert!(!fixture.built_path("dist", agent).exists());
        }
    }
}

#[test]
fn pi_readonly_agents_use_the_pinned_extensions_parsed_tool_form() {
    let fixture = Fixture::new("pi-readonly", PI_EXT);
    fixture.prompt(
        REVIEWER,
        "reviewer",
        "readonly: true\ntools: [Read, Grep, Find, Ls]\n",
        "Read and search files. Summarize your findings.",
    );

    fixture.build("dist").assert().success();
    let definition = fixture.read("dist", PI_AGENT);
    assert_eq!(
        field(&definition, "tools").map(|value| value.trim_matches(['\'', '"'])),
        Some("read, grep, find, ls"),
        "{definition}"
    );
    for key in ["extensions", "subagentOnlyExtensions"] {
        assert!(
            matches!(field(&definition, key), Some("\"\"" | "''")),
            "missing explicit empty {key}: {definition}"
        );
    }
    assert!(field(&definition, "readonly").is_none(), "{definition}");
    assert!(
        definition.contains("Read and search files."),
        "{definition}"
    );
    fixture.cmd("lint").assert().success();
}

#[test]
fn an_explicit_empty_tool_list_cannot_be_reinterpreted_as_host_defaults() {
    for (tag, settings, host, agent) in [
        (
            "antigravity-empty",
            ANTIGRAVITY,
            "antigravity",
            ANTIGRAVITY_AGENT,
        ),
        ("pi-empty", PI_EXT, "pi", PI_AGENT),
    ] {
        let fixture = Fixture::new(tag, settings);
        fixture.prompt(REVIEWER, "reviewer", "tools: []\n", "Review files.");
        let output = fixture.build("dist").output().unwrap();
        if output.status.success() {
            let definition = fixture.read("dist", agent);
            for key in ["tools", "extensions", "subagentOnlyExtensions"] {
                assert!(
                    matches!(field(&definition, key), Some("\"\"" | "''")),
                    "missing explicit empty {key}: {definition}"
                );
            }
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains(host) && stderr.contains("reviewer"),
                "{stderr}"
            );
            assert!(!fixture.built_path("dist", agent).exists());
        }
    }
}

#[test]
fn collection_mode_drops_both_targets_even_with_pi_subagents_enabled() {
    let fixture = Fixture::new(
        "collection",
        "plugins_dir: plugins\ntargets: {supported: [antigravity, pi], pi: {subagents: pi-subagents-0.90.0}}\n",
    );
    fixture.prompt(
        "plugins/demo/skills/review.md",
        "review",
        "",
        "Review files.",
    );
    fixture.prompt(
        "plugins/demo/agents/reviewer.md",
        "reviewer",
        "",
        "Review files.",
    );
    fixture.prompt(
        "plugins/demo/instructions/rules.md",
        "rules",
        "",
        "Review rules.",
    );
    for host in ["antigravity", "pi"] {
        let build = fixture
            .build("dist")
            .args(["--target", host, "--sourcemap"])
            .assert()
            .success();
        let stderr = String::from_utf8_lossy(&build.get_output().stderr);
        assert!(stderr.contains("built 0 file(s)"), "{stderr}");
        assert!(
            !fixture
                .built_path("dist", &format!(".weaft/{host}.sourcemap.json"))
                .is_file()
        );
    }
}

#[test]
fn antigravity_and_pi_build_only_when_a_project_lists_them() {
    let fixture = Fixture::new("implicit-hosts", "");
    fixture.prompt(SKILL, "review", "", "Review files.");
    // Antigravity rejects this restriction, so an implicit build would fail.
    fixture.prompt(REVIEWER, "reviewer", "readonly: true\n", "Review files.");
    for (settings, out) in [("", "omitted"), ("targets: {supported: []}\n", "empty")] {
        fixture.manifest(settings);
        fixture.build(out).assert().success();
        let mut built: Vec<_> = fs::read_dir(fixture.built_path(out, ""))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        built.sort();
        assert_eq!(
            built,
            ["agents-md", "claude-code", "codex", "cursor", "opencode"]
        );
        fixture.cmd("lint").assert().success();
    }

    fs::remove_file(fixture.0.join(REVIEWER)).unwrap();
    fixture.manifest("targets: {supported: [claude-code, antigravity, pi]}\n");
    fixture.build("listed").assert().success();
    assert!(fixture.built_path("listed", PI_SKILL).is_file());
    assert!(
        fixture
            .built_path("listed", "antigravity/.agents/skills/review/SKILL.md")
            .is_file()
    );
}

#[test]
fn an_explicit_target_builds_a_host_the_project_does_not_list() {
    let fixture = Fixture::new("explicit-host", "");
    fixture.prompt(SKILL, "review", "", "Review files.");
    fixture
        .build("dist")
        .args(["--target", "pi"])
        .assert()
        .success();
    assert!(fixture.built_path("dist", PI_SKILL).is_file());
}

#[test]
fn init_defaults_exclude_antigravity_and_pi() {
    let fixture = Fixture::new("init-hosts", "");
    weaft()
        .current_dir(&fixture.0)
        .args(["init", "demo", "--path", "."])
        .assert()
        .success();
    let project = weaft_core::parse::load_project(&fixture.0.join("demo")).unwrap();
    assert_eq!(project.info.targets.supported, ["claude-code", "cursor"]);
}

#[test]
fn targets_exposes_the_base_pi_host_and_its_project_opt_in() {
    weaft()
        .arg("targets")
        .assert()
        .success()
        .stdout(predicate::str::contains("antigravity"))
        .stdout(predicate::str::contains("pi-subagents-0.90.0"));
}

#[test]
fn pi_rejects_permission_rules_it_cannot_preserve() {
    let fixture = Fixture::new("pi-native-permission", PI_EXT);
    for field in ["permission", "permissions"] {
        fixture.prompt(
            REVIEWER,
            "reviewer",
            &format!("tools: [Read]\n{field}: {{read: deny}}\n"),
            "Review files.",
        );
        fixture.build("dist").assert().failure().stderr(
            predicate::str::contains("pi")
                .and(predicate::str::contains("reviewer"))
                .and(predicate::str::contains(field)),
        );
        assert!(!fixture.built_path("dist", PI_AGENT).exists());
    }
}

#[test]
fn pi_rejects_an_ambiguous_profile_and_reserved_chain_names() {
    let fixture = Fixture::new(
        "pi-ambiguous",
        "targets:\n  supported: [pi]\n  pi: {}\n  pi: {subagents: pi-subagents-0.90.0}\n",
    );
    fixture.prompt(REVIEWER, "reviewer", "", "Review files.");
    fixture
        .build("dist")
        .assert()
        .failure()
        .stderr(predicate::str::contains("duplicate").and(predicate::str::contains("pi")));
    assert!(!fixture.built_path("dist", PI_AGENT).exists());

    fixture.manifest(PI_EXT);
    fixture.prompt(REVIEWER, "reviewer.chain", "", "Review files.");
    fixture
        .build("dist")
        .assert()
        .failure()
        .stderr(predicate::str::contains("reserved").and(predicate::str::contains(".chain")));
    assert!(
        !fixture
            .built_path("dist", "pi/.pi/agents/reviewer.chain.md")
            .exists()
    );
}
