use super::*;

const HOSTS: &str = "targets: {supported: [codex, claude-code]}\n";

#[test]
fn string_null_and_quoted_models_load() {
    let fixture = Fixture::new("model-strings", "targets: {supported: [claude-code]}\n");
    for (model, expected) in [
        ("model: opus\n", Some("opus")),
        ("model: null\n", None),
        ("model: \"true\"\n", Some("true")),
        ("model: '1'\n", Some("1")),
        ("model: \"\"\n", Some("")),
        ("", None),
    ] {
        fixture.agent("reviewer", model);
        let project = fixture.load();
        // Null and absent both mean no model; quoted scalars stay strings.
        let loaded = artifact(&project, "reviewer")
            .frontmatter
            .fields
            .get("model")
            .map(json)
            .filter(|value| !value.is_null());
        assert_eq!(loaded, expected.map(|text| json!(text)), "{model}");
        let build = run(fixture.build("dist"));
        assert!(build.success, "{model}: {}", build.stderr);
    }
    fixture.agent("reviewer", "model: \"true\"\n");
    fixture.build("quoted").assert().success();
    let agent = fixture.read("quoted/claude-code/agents/reviewer.md");
    assert!(
        matches!(field(&agent, "model"), Some("'true'" | "\"true\"")),
        "{agent}"
    );
}

#[test]
fn non_string_models_fail_to_load_at_the_model_value() {
    let fixture = Fixture::new("model-types-api", HOSTS);
    for value in ["true", "1", "1.5", "[opus]", "{tier: opus}"] {
        fixture.agent(
            "reviewer",
            &format!("model: {value}\ntargets:\n  codex: {{model: gpt-6.2-sol}}\n"),
        );
        match weaft_core::parse::load_project(&fixture.0) {
            Err(weaft_core::WeftError::Frontmatter {
                path, src, span, ..
            }) => {
                assert!(path.ends_with(AGENT), "{value}: {}", path.display());
                let line_start = src[..span.offset()].rfind('\n').map_or(0, |at| at + 1);
                assert!(
                    src[line_start..].starts_with("model:"),
                    "{value}: span points at {:?}",
                    &src[line_start..]
                );
            },
            Err(other) => panic!("{value}: expected a frontmatter error, got {other:?}"),
            Ok(_) => panic!("{value}: a non-string model must not load"),
        }
    }
}

#[test]
fn non_string_models_fail_in_every_command_despite_a_native_override() {
    let fixture = Fixture::new("model-types-cli", HOSTS);
    for value in ["true", "1", "1.5", "[opus]", "{tier: opus}"] {
        fixture.agent(
            "reviewer",
            &format!("model: {value}\ntargets:\n  codex: {{model: gpt-6.2-sol}}\n"),
        );
        for command in ["build", "preview", "lint", "tokens"] {
            let result = run(fixture.cmd(command));
            assert_eq!(result.code, Some(1), "{command} {value}: {}", result.stderr);
            // The error path comes from a `PathBuf`, so Windows prints backslashes.
            let stderr = result.stderr.replace('\\', "/");
            assert!(
                stderr.contains(&format!("invalid frontmatter in {AGENT}"))
                    && stderr.contains("expected a `model` string or null"),
                "{command} {value}: {stderr}"
            );
        }
        assert!(!fixture.0.join("dist").exists());
    }
}

#[test]
fn a_non_string_model_in_an_excluded_plugin_still_fails_to_load() {
    let fixture = Fixture::new(
        "model-excluded",
        "plugins_dir: plugins\ntargets: {supported: [codex, claude-code]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
    );
    let manifest = "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\n";
    fixture.write("plugins/demo/plugin.yaml", manifest);
    fixture.write("plugins/other/plugin.yaml", manifest);
    fixture.source(
        "plugins/demo/agents/reviewer.md",
        "Reviews files.",
        "",
        "Review files.",
    );
    fixture.source(
        "plugins/other/agents/helper.md",
        "Helps.",
        "model: true\ntargets:\n  codex: {model: gpt-6.2-sol}\n",
        "Help.",
    );
    for command in ["build", "preview", "lint", "tokens"] {
        let result = run({
            let mut command = fixture.cmd(command);
            command.args(["--plugin", "demo"]);
            command
        });
        assert_eq!(result.code, Some(1), "{command}: {}", result.stderr);
        assert!(
            result.stderr.contains("helper.md") && result.stderr.contains("model"),
            "{command}: {}",
            result.stderr
        );
    }
    assert!(!fixture.0.join("dist").exists());
}
