use super::*;

#[test]
fn a_true_branch_wins_over_a_direct_value_authored_after_it() {
    let fixture = flat_api_fixture(
        "when-first",
        "  codex:\n    when:\n      deep: {model: gpt-6.2-astra}\n    model: gpt-6.2-sol\n  claude-code:\n    when:\n      deep: {tools: [Write]}\n    tools: [Read, Grep]\n",
    );
    let project = fixture.load();
    for (host, key, selected, direct) in [
        (
            "codex",
            "model",
            json!("gpt-6.2-astra"),
            json!("gpt-6.2-sol"),
        ),
        (
            "claude-code",
            "tools",
            json!(["Write"]),
            json!(["Read", "Grep"]),
        ),
    ] {
        let deep = view(select_flat(&project, "reviewer", host, &[("deep", "true")]));
        assert_eq!(get(&deep, key), Some(selected.clone()), "{host}");
        let leaf = deep.leaf(key).unwrap();
        assert_eq!(leaf.path, format!("targets.{host}.when.deep.{key}"));
        assert_eq!(json(&leaf.value), selected, "{host}");
        for overrides in [&[][..], &[("deep", "false")][..]] {
            let base = view(select_flat(&project, "reviewer", host, overrides));
            assert_eq!(get(&base, key), Some(direct.clone()), "{host}");
            assert_eq!(
                base.leaf(key).unwrap().path,
                format!("targets.{host}.{key}")
            );
        }
    }
    let mut build = fixture.build("dist");
    build.args(["--param", "deep=true"]);
    let run = run(build);
    assert!(run.success, "{}", run.stderr);
    let codex = fixture.read(&format!("dist/{CODEX_AGENT}"));
    assert_eq!(toml_value(&codex, "model"), Some("gpt-6.2-astra"));
}

#[test]
fn a_declared_boolean_without_a_default_is_inactive_until_set() {
    let fixture = Fixture::new(
        "defaultless",
        "targets: {supported: [codex]}\nparameters:\n  bare: {type: bool}\n",
    );
    fixture.agent(
        "reviewer",
        "targets:\n  codex:\n    when:\n      bare: {model: gpt-6.2-sol}\n",
    );
    let project = fixture.load();
    let unset = view(select_flat(&project, "reviewer", "codex", &[]));
    assert_eq!(get(&unset, "model"), None);
    assert!(view_leaf_inactive(&unset, "targets.codex.when.bare.model"));
    let set = view(select_flat(
        &project,
        "reviewer",
        "codex",
        &[("bare", "true")],
    ));
    assert_eq!(get(&set, "model"), Some(json!("gpt-6.2-sol")));

    fixture.build("unset").assert().success();
    let agent = fixture.read(&format!("unset/{CODEX_AGENT}"));
    assert_eq!(toml_value(&agent, "model"), None, "{agent}");
    fixture
        .build("set")
        .args(["--param", "bare=true"])
        .assert()
        .success();
    let agent = fixture.read(&format!("set/{CODEX_AGENT}"));
    assert_eq!(toml_value(&agent, "model"), Some("gpt-6.2-sol"), "{agent}");
}

fn view_leaf_inactive(view: &OverrideView, path: &str) -> bool {
    view.leaves()
        .iter()
        .find(|leaf| leaf.path == path)
        .is_some_and(|leaf| !leaf.active)
}

#[test]
fn templates_see_raw_metadata_while_frontmatter_uses_overrides() {
    let fixture = Fixture::new(
        "raw-template",
        "targets: {supported: [claude-code, codex, antigravity]}\n",
    );
    fixture.source(
            AGENT,
            "Base agent.",
            "targets:\n  claude-code: {tools: [Read, Grep]}\n  codex: {description: Codex agent.}\n  antigravity: {description: Antigravity agent.}\n",
            "RAW[{{ agent.description }}|{{ agent.tools | join(\",\") }}]",
        );
    fixture.source(
        SKILL,
        "Base skill.",
        "targets:\n  codex: {description: Codex skill.}\n",
        "RAW[{{ skill.description }}]",
    );

    // Preview prints one host, so each host is previewed on its own.
    for (host, overridden) in [
        ("claude-code", &["tools:\n- Read\n- Grep\n"][..]),
        (
            "codex",
            &[
                "description = \"Codex agent.\"",
                "description: Codex skill.",
            ],
        ),
        ("antigravity", &["description: Antigravity agent."]),
    ] {
        let mut command = fixture.cmd("preview");
        command.args(["--target", host]);
        let preview = run(command);
        assert!(preview.success, "{host}: {}", preview.stderr);
        let out = &preview.stdout;
        assert_eq!(out.matches("RAW[Base agent.|]").count(), 1, "{host}: {out}");
        assert_eq!(out.matches("RAW[Base skill.]").count(), 1, "{host}: {out}");
        for leaked in ["RAW[Codex", "RAW[Antigravity", "|Read"] {
            assert!(!out.contains(leaked), "{host}: {out}");
        }
        for frontmatter in overridden {
            assert!(out.contains(frontmatter), "{host}: {frontmatter}\n{out}");
        }
    }
}
