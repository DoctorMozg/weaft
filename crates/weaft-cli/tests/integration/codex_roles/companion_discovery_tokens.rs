use super::*;

fn assert_nested_lookup_preview(project: &Path, caller: &str) {
    let preview = run(project, &TOKEN_PREVIEW);
    let diagnostics = stderr(&preview);
    assert_eq!(preview.status.code(), Some(1), "{diagnostics}");
    assert!(preview.stdout.is_empty());
    let mut lines = diagnostics.lines().filter(|line| !line.trim().is_empty());
    assert_eq!(
        lines.next(),
        Some("weaft::compile::render"),
        "{diagnostics}"
    );
    let mut cause = String::new();
    for line in lines {
        assert!(line.starts_with(char::is_whitespace), "{diagnostics}");
        cause.extend(line.chars().filter(|ch| !ch.is_whitespace() && *ch != '│'));
    }
    // The authored Alpha path also names the beneficiary in the publisher's report.
    for detail in ["codex dispatch from", caller, MISSING_ROLE] {
        assert!(
            cause.contains(&detail.replace(' ', "")),
            "missing {detail:?}: {diagnostics}"
        );
    }
}

#[cfg(unix)]
#[test]
fn tokens_accounting_final_checks_required_role_include_with_a_warm_cache() {
    use std::os::unix::fs::symlink;

    let scratch = token_probe();
    let project = scratch.path();
    fs::remove_file(project.join(ENTRY)).unwrap();
    let warm_skill = "plugins/alpha/skills/a-warm/SKILL.md";
    let partial_skill = "plugins/alpha/skills/z-probe/SKILL.md";
    let role = "plugins/alpha/agents/local.md";
    let included = "plugins/alpha/partials/body.txt";
    for (path, name) in [(warm_skill, "a-warm"), (partial_skill, "z-probe")] {
        write_token_fixture(
            project,
            path,
            format!(
                "---\nname: {name}\ndescription: Dispatches a local role.\n---\n{{{{ dispatch('alpha:local') }}}}\n"
            ),
        );
    }
    write_token_fixture(
        project,
        role,
        "---\nname: local\ndescription: Reads a required include.\n---\nRole body.\n{% include 'partials/body.txt' %}\n",
    );
    write_token_fixture(project, included, "Required text.\n");
    let warm_rows = ["[alpha] a-warm", "[alpha] z-probe", LOCAL_ROW];
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &warm_rows);

    write_token_fixture(
        project,
        "plugins/alpha/skills/z-probe/retired/SKILL.md",
        "Unused nested skill.\n",
    );
    symlink(
        "../../partials/body.txt",
        project.join("plugins/alpha/skills/z-probe/body##codex.txt"),
    )
    .unwrap();
    let warm = run(project, &TOKEN_QUERY);
    fs::remove_file(project.join(warm_skill)).unwrap();
    let cold = run(project, &TOKEN_QUERY);

    let finding = (
        WLP019,
        &[
            "[alpha]",
            "codex dispatch from z-probe",
            partial_skill,
            role,
            included,
            "raw variant templates",
        ][..],
    );
    failing_tokens(&warm, &warm_rows, &[finding]);
    failing_tokens(&cold, &["[alpha] z-probe"], &[finding]);
    assert_eq!(warm.stderr, cold.stderr);
    assert_surviving_token_rows(&warm, &clean, &warm_rows);
}

#[test]
fn tokens_accounting_final_ignores_unused_discovery_after_a_failed_entry_dispatch() {
    let scratch = token_probe();
    let project = scratch.path();
    independent_followup(project);
    simple_role(project, "beta", "reviewer");
    let entry = ENTRY_BODY.replace("Entry body.\n", ROLE_CALL);
    write_token_fixture(project, ENTRY, &entry);
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, FOLLOWUP_ROW, REVIEWER_ROW, SECOND_ROLE_ROW],
    );

    write_token_fixture(project, ENTRY, format!("{entry}{{{{ missing_input }}}}\n"));
    let failed = run(project, &TOKEN_QUERY);
    let surviving = [FOLLOWUP_ROW, SECOND_ROLE_ROW];
    assert_token_rows(&failed, &surviving);
    assert_eq!(failed.status.code(), Some(1), "{}", stderr(&failed));
    let finding = ["[alpha]", "codex", ENTRY, "undefined value"];
    assert_token_diagnostic(&stderr(&failed), WLT001, &finding);
    assert_surviving_token_rows(&failed, &clean, &surviving);

    write_token_fixture(
        project,
        "plugins/alpha/skills/entry/retired/SKILL.md",
        "Unused nested skill.\n",
    );
    let incidental = run(project, &TOKEN_QUERY);
    assert_token_diagnostic(&stderr(&incidental), WLT001, &finding);
    assert_same_token_query(&incidental, &failed);
}

#[test]
fn tokens_reports_attempted_and_rejected_companions_on_both_sides_of_a_discovery_error() {
    let scratch = token_probe();
    let project = scratch.path();
    independent_followup(project);
    simple_role(project, "beta", "reviewer");
    let ordinary = [ENTRY_ROW, FOLLOWUP_ROW, SECOND_ROLE_ROW];
    let nested = "plugins/alpha/skills/entry/m-rejected/SKILL.md";
    for companion in [
        "plugins/alpha/skills/entry/a-readable/Guide.md",
        "plugins/alpha/skills/entry/z-readable/step.md",
    ] {
        write_token_fixture(project, companion, ROLE_CALL);
        assert_clean_tokens(
            &run(project, &TOKEN_QUERY),
            &[ENTRY_ROW, FOLLOWUP_ROW, REVIEWER_ROW, SECOND_ROLE_ROW],
        );
        write_token_fixture(project, companion, "Plain companion.\n");
        let inert = run(project, &TOKEN_QUERY);
        assert_clean_tokens(&inert, &ordinary);
        write_token_fixture(project, nested, "Invalid nested skill.\n");
        assert_same_token_query(&run(project, &TOKEN_QUERY), &inert);

        let discovery = (WLT001, &["[alpha]", "codex", nested, "nested SKILL.md"][..]);
        write_token_fixture(project, companion, ROLE_CALL);
        let affected = run(project, &TOKEN_QUERY);
        failing_tokens(&affected, &ordinary, &[discovery]);
        assert_eq!(affected.stdout, inert.stdout);

        write_token_fixture(project, companion, MISSING_CALL);
        let rejected = run(project, &TOKEN_QUERY);
        failing_tokens(
            &rejected,
            &ordinary,
            &[
                discovery,
                (
                    WLT001,
                    &["[alpha]", "codex dispatch from", companion, MISSING_ROLE],
                ),
            ],
        );
        assert_eq!(rejected.stdout, inert.stdout);
        fs::remove_file(project.join(companion)).unwrap();
        fs::remove_file(project.join(nested)).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn tokens_probes_safe_companions_without_admitting_hidden_or_escaping_paths() {
    use std::os::unix::fs::symlink;

    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, STEP, ROLE_CALL);
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, REVIEWER_ROW]);

    let directory = project.join("plugins/alpha/skills/entry/references");
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("escape.md"), MISSING_CALL).unwrap();
    fs::write(directory.join(".hidden.md"), MISSING_CALL).unwrap();
    symlink(".hidden.md", directory.join("visible.md")).unwrap();
    symlink(
        outside.path().join("escape.md"),
        directory.join("escape.md"),
    )
    .unwrap();
    let input = directory.join(non_utf8_companion());
    if let Err(error) = fs::write(&input, MISSING_CALL) {
        assert!(
            cfg!(target_os = "macos") && error.raw_os_error() == Some(92),
            "{error}"
        );
        return;
    }
    let relative = input.strip_prefix(project).unwrap().to_string_lossy();
    let rejected = run(project, &TOKEN_QUERY);
    failing_tokens(
        &rejected,
        &[ENTRY_ROW],
        &[
            (WLT001, &["[alpha]", "codex", &relative, "not UTF-8"]),
            (
                WLT001,
                &[
                    "[alpha]",
                    "codex",
                    "plugins/alpha/skills/entry/references/escape.md",
                    "resolves outside the unit",
                ],
            ),
        ],
    );

    write_token_fixture(project, STEP, "Plain companion.\n");
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW]);
}

#[test]
fn tokens_reports_nested_lookup_and_raw_variant_with_caller_and_host() {
    for (caller, root, directory) in [
        (STEP, "plugins/alpha/skills/entry", "references"),
        (PROCEDURE, "plugins/alpha", "shared"),
    ] {
        let scratch = token_probe();
        let project = scratch.path();
        independent_followup(project);
        simple_role(project, "beta", "reviewer");
        write_token_fixture(
            project,
            caller,
            format!("{{% include '{directory}/wrapper.j2' %}}"),
        );
        write_token_fixture(
            project,
            &format!("{root}/{directory}/wrapper.j2"),
            format!("{{% include '{directory}/body.j2' %}}"),
        );
        let body = format!("{root}/{directory}/body.j2");
        write_token_fixture(project, &body, ROLE_CALL);
        let ordinary = [ENTRY_ROW, FOLLOWUP_ROW, SECOND_ROLE_ROW];
        assert_clean_tokens(
            &run(project, &TOKEN_QUERY),
            &[ENTRY_ROW, FOLLOWUP_ROW, REVIEWER_ROW, SECOND_ROLE_ROW],
        );
        write_token_fixture(project, &body, format!("{ROLE_CALL}{MISSING_CALL}"));
        failing_tokens(
            &run(project, &TOKEN_QUERY),
            &ordinary,
            &[(
                WLT001,
                &["[alpha]", "codex dispatch from", caller, MISSING_ROLE],
            )],
        );

        assert_nested_lookup_preview(project, caller);

        let variant = format!("{root}/scripts/lesson##codex.sh");
        write_token_fixture(project, &variant, "Inert variant.\n");
        write_token_fixture(
            project,
            &body,
            format!("{ROLE_CALL}{{% set raw = 'scripts/lesson##codex.sh' %}}{{% include raw %}}"),
        );
        let parts = ["[alpha]", caller, variant.as_str(), "raw variant templates"];
        let query = run(project, &TOKEN_QUERY);
        failing_tokens(&query, &ordinary, &[(WLP019, &parts)]);
        let diagnostic = stderr(&query).replace("##codex", "");
        assert_token_diagnostic(&diagnostic, WLP019, &["codex", caller]);

        let preview = run(project, &TOKEN_PREVIEW);
        let report = stderr(&preview);
        assert_eq!(preview.status.code(), Some(1), "{report}");
        assert!(preview.stdout.is_empty());
        assert_token_diagnostic(&report, WLP019, &["[alpha]", caller]);
    }
}

#[test]
fn tokens_keeps_same_package_companion_copy_after_root_read_or_render_failure() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, STEP, ROLE_CALL);
    write_token_fixture(project, PROCEDURE, "Plain procedure.\n");
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, REVIEWER_ROW]);

    for (body, cause) in [
        (&[0xff][..], "invalid utf-8"),
        (&b"{{ missing_input }}"[..], "undefined value"),
    ] {
        write_token_fixture(project, PROCEDURE, body);
        let failed = run(project, &TOKEN_QUERY);
        failing_tokens(
            &failed,
            &[ENTRY_ROW, REVIEWER_ROW],
            &[(WLT001, &["[alpha]", "codex", PROCEDURE, cause])],
        );
        assert_eq!(failed.stdout, clean.stdout);
    }
    delta_role(project, false);
    let delta = ["tokens", "--target", "codex", "--plugin", "delta"];
    let excluded = run(project, &delta);
    assert_clean_tokens(&excluded, &[OTHER_ROW, INDEPENDENT_ROW]);
    write_token_fixture(
        project,
        "plugins/alpha/scripts/lesson##unknown.sh",
        "Inert variant.\n",
    );
    assert_same_token_query(&run(project, &delta), &excluded);
}
