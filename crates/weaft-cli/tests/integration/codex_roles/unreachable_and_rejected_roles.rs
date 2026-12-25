use super::*;

fn assert_no_package_validation(diagnostics: &str) {
    for rule in ["WLP005", "WLP007"] {
        assert!(!diagnostics.contains(rule), "{diagnostics}");
    }
}

#[test]
fn filtered_lint_keeps_inactive_reached_override_host() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let role = project.join(INVALID_ROLE_SOURCE);
    let body = fs::read_to_string(&role).unwrap().replace(
        "targets:\n",
        "targets:\n  claude-code: {mystery_knob: true}\n",
    );
    fs::write(role, body).unwrap();
    let output = run(project, &["lint", "--plugin", "alpha"]);
    let diagnostics = stderr(&output);
    assert_eq!(
        diagnostics
            .lines()
            .filter(|line| line.contains("WLC005")
                && line.contains("[beta]")
                && line.contains("targets.claude-code.mystery_knob")
                && line.contains("beneficiary `alpha`")
                && line.contains(INVALID_ROLE_SOURCE)
                && line.contains("reviewer → claude-code,"))
            .count(),
        1,
        "{diagnostics}"
    );
}

#[test]
fn tokens_keeps_independent_role_row_after_reached_override_rejection() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    prepare_token_role_errors(project);
    let query = [
        "tokens", "--target", "codex", "--plugin", "alpha", "--plugin", "delta",
    ];
    let control = run(project, &query);
    assert!(control.status.success(), "{}", stderr(&control));
    let rows = String::from_utf8_lossy(&control.stdout);
    let independent: Vec<_> = rows
        .lines()
        .filter(|line| line.contains("[delta]"))
        .collect();
    assert_eq!(independent.len(), 2, "{rows}");
    assert!(
        independent
            .iter()
            .any(|line| line.contains("independent (subagent):")),
        "{rows}"
    );
    assert!(rows.contains("[beta] reviewer (subagent):"), "{rows}");

    let role = project.join(INVALID_ROLE_SOURCE);
    let body = fs::read_to_string(&role).unwrap().replace(
        "    when:\n",
        "    when:\n      ghost: {model: unreachable}\n",
    );
    fs::write(role, body).unwrap();
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    let rows = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert_eq!(
        diagnostics
            .lines()
            .filter(|line| line.starts_with("error[WLC016 ")
                && line.contains("targets.codex.when.ghost")
                && line.contains(INVALID_ROLE_SOURCE)
                && line.contains("beneficiary `alpha`"))
            .count(),
        1,
        "{diagnostics}"
    );
    assert_eq!(
        rows.lines()
            .filter(|line| line.contains("[delta]"))
            .collect::<Vec<_>>(),
        independent,
        "{rows}"
    );
    assert!(!rows.contains("[beta] reviewer (subagent):"), "{rows}");
}

#[test]
fn unreachable_role_leaves_filtered_ordinary_tokens_unchanged() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    let skill = project.join("plugins/alpha/skills/entry");
    let beta = project.join("plugins/beta");
    fs::create_dir_all(skill.join("references")).unwrap();
    fs::create_dir_all(beta.join("agents")).unwrap();
    fs::write(
        project.join("weaft.yaml"),
        "name: token-probe\nversion: 0.1.0\nplugins_dir: plugins\ntargets: {supported: [codex]}\n",
    )
    .unwrap();
    fs::write(
        project.join("plugins/alpha/plugin.yaml"),
        "description: Alpha package.\nversion: 1.0.0\nauthor: {name: Test}\n",
    )
    .unwrap();
    fs::write(beta.join("plugin.yaml"), "description: Beta source.\n").unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: entry\ndescription: Entry skill.\n---\nEntry body.\n",
    )
    .unwrap();
    fs::write(
        skill.join("references/step.md"),
        "{{ absent_companion_value }}\n",
    )
    .unwrap();

    let query = ["tokens", "--target", "codex", "--plugin", "alpha"];
    let control = run(project, &query);
    assert!(control.status.success(), "{}", stderr(&control));
    assert!(String::from_utf8_lossy(&control.stdout).contains("[alpha] entry:"));
    fs::write(beta.join("agents/unused.md"),
        "---\nname: unused\ndescription: Unused role.\ntargets: {supported: [codex]}\n---\nUnused role.\n",
    ).unwrap();

    assert_same_token_query(&run(project, &query), &control);

    let metadata = project.join("plugins/alpha/plugin.yaml");
    let yaml = fs::read_to_string(&metadata).unwrap();
    fs::write(metadata, format!("{yaml}dependencies: [beta]\n")).unwrap();
    assert_same_token_query(&run(project, &query), &control);
}

#[test]
fn filtered_lint_keeps_reached_scoped_main_agent_finding() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        manifest,
        format!("{yaml}lint: {{rules: {{WLC003: error}}}}\n"),
    )
    .unwrap();
    let role = project.join(INVALID_ROLE_SOURCE);
    let authored = fs::read_to_string(&role)
        .unwrap()
        .replace("targets:\n", "main_agent: true\ntargets:\n");
    fs::write(
        project.join("plugins/beta/agents/unused.md"),
        authored.replace("name: reviewer", "name: unused"),
    )
    .unwrap();
    for (body, failure) in [
        (authored.clone(), None),
        (
            format!("{authored}\n{{{{ missing_role_body }}}}\n"),
            Some("missing_role_body"),
        ),
        (
            authored.replace("    when:\n", "    when:\n      ghost: {model: invalid}\n"),
            Some("targets.codex.when.ghost"),
        ),
    ] {
        fs::write(&role, body).unwrap();
        let output = run(project, &["lint", "--plugin", "alpha"]);
        let diagnostics = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{diagnostics}");
        if let Some(failure) = failure {
            assert!(diagnostics.contains(failure), "{diagnostics}");
        } else {
            assert!(!diagnostics.contains("WLT001"), "{diagnostics}");
            assert!(!diagnostics.contains("WLC016"), "{diagnostics}");
        }
        assert_eq!(
            diagnostics
                .lines()
                .filter(|line| line.starts_with("error[WLC003 ")
                    && line.contains("[beta]")
                    && line.contains("authored `main_agent`")
                    && line.contains("beneficiary `alpha`")
                    && line.contains("reviewer → antigravity,")
                    && line.contains(INVALID_ROLE_SOURCE))
                .count(),
            1,
            "{failure:?}: {diagnostics}"
        );
        assert!(
            !diagnostics.contains("plugins/beta/agents/unused.md"),
            "{diagnostics}"
        );
    }
}

#[test]
fn tokens_rejects_selected_root_variant_without_emitted_roles() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("orphan"), project);
    fs::write(project.join("plugins/orphan/plugin.yaml"), "license: MIT\n").unwrap();
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        manifest,
        yaml.split_inclusive('\n')
            .filter(|line| !line.starts_with("marketplace:"))
            .collect::<String>(),
    )
    .unwrap();
    let orphan = run(project, &["tokens", "--target", "codex"]);
    assert!(orphan.status.success(), "{}", stderr(&orphan));
    assert!(!String::from_utf8_lossy(&orphan.stdout).contains("(subagent)"));
    assert_no_package_validation(&stderr(&orphan));

    let skills = project.join("plugins/selected/skills");
    fs::create_dir_all(&skills).unwrap();
    fs::write(
        project.join("plugins/selected/plugin.yaml"),
        "description: Selected package.\nversion: 1.0.0\nauthor: {name: Test}\n",
    )
    .unwrap();
    fs::write(
        skills.join("entry.md"),
        "---\nname: entry\ndescription: Entry skill.\n---\nEntry body.\n",
    )
    .unwrap();
    let query = [
        "tokens", "--target", "codex", "--plugin", "selected", "--plugin", "orphan",
    ];
    let control = run(project, &query);
    assert!(control.status.success(), "{}", stderr(&control));
    let rows = String::from_utf8_lossy(&control.stdout);
    assert!(rows.contains("[selected] entry:"), "{rows}");
    assert!(!rows.contains("(subagent)"), "{rows}");

    let malformed = "plugins/selected/scripts/demo##unknown.sh";
    fs::create_dir_all(project.join("plugins/selected/scripts")).unwrap();
    fs::write(project.join(malformed), "inert fixture\n").unwrap();
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    assert_eq!(output.stdout, control.stdout);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert!(
        diagnostics
            .lines()
            .any(|line| line.starts_with("error[WLP019 ")
                && line.contains("[selected]")
                && line.contains("`codex`")
                && line.contains(malformed)),
        "{diagnostics}"
    );
    assert_no_package_validation(&diagnostics);
}
