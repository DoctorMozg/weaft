use super::*;

fn assert_tokens_ignores_reached_field_lint(project: &Path) {
    let tokens = run(
        project,
        &["tokens", "--target", "codex", "--plugin", "alpha"],
    );
    let report = stderr(&tokens);
    assert_eq!(tokens.status.code(), Some(0), "{report}");
    assert!(
        !report.contains("WLC003") && !report.contains("WLC005"),
        "{report}"
    );
    assert!(String::from_utf8_lossy(&tokens.stdout).contains("  [beta] reviewer (subagent):"));
}

fn assert_token_pin_advisories(diagnostics: &str) {
    for (plugin, value, path, beneficiary) in [
        ("[alpha]", "own pin", "plugins/alpha/agents/local.md", None),
        (
            "[beta]",
            "reached pin",
            INVALID_ROLE_SOURCE,
            Some("beneficiary `alpha`"),
        ),
    ] {
        assert_eq!(
            diagnostics
                .lines()
                .filter(|line| line.contains("WLC017")
                    && line.contains(plugin)
                    && line.contains(value)
                    && line.contains(path)
                    && beneficiary
                        .map_or_else(|| !line.contains("beneficiary"), |name| line.contains(name)))
                .count(),
            1,
            "{diagnostics}"
        );
    }
}

fn assert_dependency_parameter_error(diagnostics: &str) {
    let code = "weaft::param::type_mismatch";
    let deep_error = "parameter `deep` expects a bool value, got `notabool`";
    assert_eq!(diagnostics.matches(code).count(), 2, "{diagnostics}");
    assert_eq!(diagnostics.matches(deep_error).count(), 1, "{diagnostics}");
    assert_eq!(
        diagnostics
            .split(code)
            .skip(1)
            .filter(|report| report.contains(deep_error))
            .count(),
        1,
        "{diagnostics}"
    );
}

const INVALID_COMPANION_SOURCE: &str = "plugins/beta/agents/companion.md";

fn prepare_companion_override_failure(project: &Path) {
    let path = project.join(INVALID_COMPANION_SOURCE);
    let body = fs::read_to_string(&path).unwrap().replace(
        "description: Test companion prompt.\n",
        "description: Test companion prompt.\ntargets: {codex: {when: {ghost: {model: unreachable}}}}\n",
    );
    fs::write(path, body).unwrap();
    fs::write(
        project.join("plugins/alpha/skills/survivor.md"),
        "---\nname: survivor\ndescription: Independent skill.\n---\nIndependent skill.\n",
    )
    .unwrap();
    fs::write(
        project.join("plugins/beta/agents/local.md"),
        "---\nname: local\ndescription: Conflicting dependency role.\n---\nConflicting role.\n",
    )
    .unwrap();
    fs::write(
        project.join("plugins/alpha/skills/entry/references/collision.md"),
        "{{ dispatch('beta:local') }}\n",
    )
    .unwrap();
    let references = project.join("plugins/alpha/skills/entry/references");
    fs::copy(references.join("step.md"), references.join("repeat.md")).unwrap();
}

fn assert_reached_authored_fields(diagnostics: &str, failure: &str) {
    for (rule, message) in [
        ("WLC003", "authored `model` field"),
        ("WLC005", "unknown field `model_reasoning_effort`"),
    ] {
        assert_eq!(
            diagnostics
                .lines()
                .filter(|line| line.starts_with(&format!("error[{rule} "))
                    && line.contains("[beta]")
                    && line.contains(message)
                    && line.contains("beneficiary `alpha`")
                    && line.contains(INVALID_ROLE_SOURCE)
                    && line.contains("reviewer → codex,"))
                .count(),
            1,
            "{failure}: {diagnostics}"
        );
    }
}

#[test]
fn filtered_lint_checks_authored_fields_of_reached_roles() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        manifest,
        format!("{yaml}lint:\n  rules: {{WLC003: error, WLC005: error}}\n"),
    )
    .unwrap();
    for name in ["reviewer", "unused"] {
        let path = project.join(format!("plugins/beta/agents/{name}.md"));
        let body = fs::read_to_string(&path).unwrap().replacen(
            "targets:",
            "model: unread-model\nmodel_reasoning_effort: high\ntargets:",
            1,
        );
        assert!(
            body.contains("model: unread-model\nmodel_reasoning_effort: high"),
            "{body}"
        );
        fs::write(path, body).unwrap();
    }

    let output = run(project, &["lint", "--plugin", "alpha"]);
    let diagnostics = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    for (rule, message) in [
        ("WLC003", "authored `model` field"),
        ("WLC005", "unknown field `model_reasoning_effort`"),
    ] {
        assert!(
            diagnostics
                .lines()
                .any(|line| line.starts_with(&format!("error[{rule} "))
                    && line.contains("[beta]")
                    && line.contains(message)
                    && line.contains("beneficiary `alpha`")
                    && line.contains("plugins/beta/agents/reviewer.md")),
            "{diagnostics}"
        );
    }
    assert!(
        !diagnostics.contains("plugins/beta/agents/unused.md"),
        "{diagnostics}"
    );
    assert!(
        !diagnostics.contains("targets.codex.model"),
        "{diagnostics}"
    );
    assert!(
        !diagnostics.contains("targets.codex.model_reasoning_effort"),
        "{diagnostics}"
    );

    assert_tokens_ignores_reached_field_lint(project);
}

#[test]
fn host_excluded_role_leaves_ordinary_tokens_query_unchanged() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("orphan"), project);
    fs::remove_dir_all(project.join("plugins/orphan/agents")).unwrap();
    fs::create_dir(project.join("plugins/orphan/skills")).unwrap();
    fs::write(
        project.join("plugins/orphan/skills/entry.md"),
        "---\nname: entry\ndescription: Entry skill.\n---\nEntry prompt.\n",
    )
    .unwrap();
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        yaml.split_inclusive('\n')
            .filter(|line| !line.starts_with("marketplace:"))
            .collect::<String>(),
    )
    .unwrap();
    let args = ["tokens", "--target", "codex"];
    let control = run(project, &args);
    assert!(control.status.success(), "{}", stderr(&control));
    assert!(String::from_utf8_lossy(&control.stdout).contains("[orphan] entry:"));

    fs::create_dir(project.join("plugins/orphan/agents")).unwrap();
    fs::write(
        project.join("plugins/orphan/agents/excluded.md"),
        "---\nname: excluded\ndescription: Claude-only role.\ntargets: {supported: [claude-code]}\n---\nExcluded prompt.\n",
    )
    .unwrap();
    let actual = run(project, &args);
    assert_eq!(actual.stdout, control.stdout);
    assert_eq!(
        actual.status.code(),
        control.status.code(),
        "{}",
        stderr(&actual)
    );
    assert_eq!(actual.stderr, control.stderr);
}

#[test]
fn tokens_reports_own_and_reached_pin_advisories() {
    let scratch = tempfile::tempdir().unwrap();
    prepare_token_role_errors(scratch.path());
    let control = run(scratch.path(), &["tokens"]);
    assert!(control.status.success(), "{}", stderr(&control));
    assert_token_pin_advisories(&stderr(&control));
}

#[test]
fn tokens_keeps_role_rows_and_diagnostics_from_independent_units() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    prepare_token_role_errors(project);
    let control = run(project, &["tokens"]);
    assert!(control.status.success(), "{}", stderr(&control));
    let control_rows = String::from_utf8_lossy(&control.stdout);
    assert!(
        control_rows.contains("[gamma] leaf (subagent):"),
        "{control_rows}"
    );
    let independent_row = control_rows
        .lines()
        .find(|line| line.contains("[delta] independent (subagent):"))
        .expect("independent role row");

    let one = run(project, &["tokens", "--param", "flag=bad"]);
    let both = run(
        project,
        &["tokens", "--param", "flag=bad", "--param", "deep=notabool"],
    );
    for output in [&one, &both] {
        let diagnostics = stderr(output);
        let rows = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            rows.lines().filter(|line| *line == independent_row).count(),
            1,
            "{rows}"
        );
        assert!(rows.contains("[delta] other:"), "{rows}");
        assert!(!rows.contains("[unused] orphan (subagent):"), "{rows}");
        assert!(!diagnostics.contains("WLP007"), "{diagnostics}");
        assert_token_pin_advisories(&diagnostics);

        assert_eq!(output.status.code(), Some(1), "{diagnostics}");
        assert_eq!(
            diagnostics
                .split("weaft::param::type_mismatch")
                .skip(1)
                .filter(|report| report.contains("parameter `flag` expects a bool"))
                .count(),
            1,
            "{diagnostics}"
        );
    }
    assert_eq!(one.stdout, control.stdout);
    let both_rows = String::from_utf8_lossy(&both.stdout);
    assert!(
        !both_rows.contains("[beta] reviewer (subagent):"),
        "{both_rows}"
    );
    assert!(
        !both_rows.contains("[gamma] leaf (subagent):"),
        "{both_rows}"
    );
    assert_dependency_parameter_error(&stderr(&both));
}

#[test]
fn failed_skill_keeps_diagnostic_only_companion_override_finding() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path().join("project");
    copy_tree(&fixture("inventory"), &project);
    let out = scratch.path().join("out");
    let build = ["build", "--plugin", "alpha", "--out", out.to_str().unwrap()];
    let seed = run(&project, &build);
    assert!(seed.status.success(), "{}", stderr(&seed));
    let before = tree_bytes(&out);

    prepare_companion_override_failure(&project);
    let lint = ["lint", "--plugin", "alpha"];
    let control = run(&project, &lint);
    assert_eq!(control.status.code(), Some(1), "{}", stderr(&control));

    assert!(stderr(&control).contains("WLP015"), "{}", stderr(&control));

    let skill = project.join("plugins/alpha/skills/entry/SKILL.md");
    let body = fs::read_to_string(&skill).unwrap();
    fs::write(
        skill,
        format!("{body}\n{{{{ missing_main_skill_value }}}}\n"),
    )
    .unwrap();
    let actual = run(&project, &lint);
    assert_eq!(actual.status.code(), Some(1), "{}", stderr(&actual));
    assert!(
        stderr(&actual).contains("missing_main_skill_value"),
        "{}",
        stderr(&actual)
    );
    assert!(!stderr(&actual).contains("WLP015"), "{}", stderr(&actual));
    for output in [&control, &actual] {
        let diagnostics = stderr(output);
        assert_eq!(
            diagnostics
                .lines()
                .filter(|line| line.starts_with("error[WLC016 ")
                    && line.contains("[beta]")
                    && line.contains("targets.codex.when.ghost")
                    && line.contains("beneficiary `alpha`")
                    && line.contains(INVALID_COMPANION_SOURCE))
                .count(),
            1,
            "{diagnostics}"
        );
    }
    let rejected = run(&project, &build);
    assert_eq!(rejected.status.code(), Some(1), "{}", stderr(&rejected));
    assert_eq!(tree_bytes(&out), before);
}

#[test]
fn filtered_lint_keeps_authored_fields_when_reached_role_fails() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        manifest,
        format!("{yaml}lint:\n  rules: {{WLC003: error, WLC005: error}}\n"),
    )
    .unwrap();
    let role = project.join(INVALID_ROLE_SOURCE);
    let authored = fs::read_to_string(&role).unwrap().replace(
        "targets:\n",
        "model: unread-model\nmodel_reasoning_effort: high\ntargets:\n",
    );
    fs::write(
        project.join("plugins/beta/agents/unused.md"),
        authored.replace("name: reviewer", "name: unused"),
    )
    .unwrap();
    for (body, failure) in [
        (
            authored.replace(
                "    when:\n",
                "    when:\n      ghost: {model: unreachable}\n",
            ),
            "targets.codex.when.ghost",
        ),
        (
            format!("{authored}\n{{{{ missing_role_value }}}}\n"),
            "missing_role_value",
        ),
    ] {
        fs::write(&role, body).unwrap();
        let output = run(project, &["lint", "--plugin", "alpha"]);
        let diagnostics = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{failure}: {diagnostics}");
        assert!(diagnostics.contains(failure), "{failure}: {diagnostics}");
        assert_reached_authored_fields(&diagnostics, failure);
        assert!(
            !diagnostics.contains("plugins/beta/agents/unused.md"),
            "{failure}: {diagnostics}"
        );
    }
}
