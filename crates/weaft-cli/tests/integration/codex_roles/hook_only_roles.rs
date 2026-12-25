use super::*;

#[test]
fn tokens_ignores_a_corrupt_standalone_companion_with_independent_roles() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    let standalone = "plugins/alpha/skills/entry/references/standalone.md";
    let mut rows = vec![ENTRY_ROW, LOCAL_ROW, REVIEWER_ROW];
    for separate_skill in [false, true] {
        if separate_skill {
            independent_followup(project);
            rows.extend([FOLLOWUP_ROW, SECOND_ROLE_ROW]);
        }
        write_token_fixture(project, standalone, "Plain companion.\n");
        let readable = run(project, &TOKEN_QUERY);
        assert_clean_tokens(&readable, &rows);
        write_token_fixture(project, standalone, [0xff]);
        assert_same_token_query(&run(project, &TOKEN_QUERY), &readable);
    }
}

#[test]
fn tokens_gates_every_copy_from_a_package_with_a_bad_root_filename() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    simple_role(project, "beta", "secondary");
    write_token_fixture(project, STEP, format!("{ROLE_CALL}{SECOND_CALL}"));
    let valid = "plugins/alpha/scripts/lesson##codex.sh";
    let malformed = "plugins/alpha/scripts/lesson##unknown.sh";
    for shared in [false, true] {
        delta_role(project, shared);
        write_token_fixture(project, valid, "Inert variant.\n");
        assert_clean_tokens(
            &run(project, &ALL_CODEX),
            &[
                ENTRY_ROW,
                OTHER_ROW,
                LOCAL_ROW,
                REVIEWER_ROW,
                SECOND_ROLE_ROW,
                INDEPENDENT_ROW,
            ],
        );
        fs::rename(project.join(valid), project.join(malformed)).unwrap();
        let mut rows = vec![ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW];
        if shared {
            rows.push(REVIEWER_ROW);
        }
        failing_tokens(
            &run(project, &ALL_CODEX),
            &rows,
            &[(
                WLP019,
                &["[alpha]", "`codex`", malformed, "unknown variant host"],
            )],
        );
        write_token_fixture(project, STEP, MISSING_CALL);
        failing_tokens(
            &run(project, &ALL_CODEX),
            &rows,
            &[
                (
                    WLP019,
                    &["[alpha]", "`codex`", malformed, "unknown variant host"],
                ),
                (
                    WLT001,
                    &["[alpha]", "codex dispatch from", STEP, MISSING_ROLE],
                ),
            ],
        );
        fs::remove_file(project.join(malformed)).unwrap();
        write_token_fixture(project, STEP, format!("{ROLE_CALL}{SECOND_CALL}"));
    }
}

#[test]
fn tokens_anchor_survives_incidental_discovery_but_not_malformed_companion_name() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    let valid = "plugins/alpha/skills/entry/scripts/lesson##codex.sh";
    let malformed = "plugins/alpha/skills/entry/scripts/lesson##unknown.sh";
    write_token_fixture(project, valid, "Inert variant.\n");
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, LOCAL_ROW, REVIEWER_ROW]);

    let nested = "plugins/alpha/skills/entry/references/SKILL.md";
    write_token_fixture(project, nested, "Inert nested skill.\n");
    assert_same_token_query(&run(project, &TOKEN_QUERY), &clean);
    write_token_fixture(project, PROCEDURE, MISSING_CALL);
    failing_tokens(
        &run(project, &TOKEN_QUERY),
        &[ENTRY_ROW, LOCAL_ROW],
        &[(
            WLT001,
            &["[alpha]", "codex dispatch from", PROCEDURE, MISSING_ROLE],
        )],
    );

    let raw = "plugins/alpha/scripts/root##codex.sh";
    write_token_fixture(project, raw, "Inert root variant.\n");
    write_token_fixture(
        project,
        PROCEDURE,
        format!("{ROLE_CALL}{{% set raw = 'scripts/root##codex.sh' %}}{{% include raw %}}"),
    );
    let variant = run(project, &TOKEN_QUERY);
    failing_tokens(
        &variant,
        &[ENTRY_ROW, LOCAL_ROW],
        &[(
            WLP019,
            &["[alpha]", raw, PROCEDURE, "raw variant templates"],
        )],
    );
    assert_token_diagnostic(&stderr(&variant).replace("##codex", ""), WLP019, &["codex"]);

    fs::remove_file(project.join(nested)).unwrap();
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    fs::rename(project.join(valid), project.join(malformed)).unwrap();
    let finding = (
        WLP019,
        &["[alpha]", "`codex`", malformed, "unknown variant host"][..],
    );
    failing_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW], &[finding]);

    independent_followup(project);
    failing_tokens(
        &run(project, &TOKEN_QUERY),
        &[
            ENTRY_ROW,
            FOLLOWUP_ROW,
            LOCAL_ROW,
            REVIEWER_ROW,
            SECOND_ROLE_ROW,
        ],
        &[finding],
    );
}

#[test]
fn tokens_uses_only_hard_hook_outcomes_for_hook_only_own_or_reached_roles() {
    for own in [true, false] {
        let scratch = token_probe();
        let project = scratch.path();
        fs::remove_file(project.join(ENTRY)).unwrap();
        let (row, prompt) = if own {
            simple_role(project, "alpha", "local");
            (LOCAL_ROW, "local prompt.\n")
        } else {
            simple_role(project, "beta", "reviewer");
            write_token_fixture(project, PROCEDURE, ROLE_CALL);
            (REVIEWER_ROW, "reviewer prompt.\n")
        };
        let count = tokens::count(prompt, CODEX.tokenizer);
        let expected = format!("  {row}: {count} (no budget)");
        for (body, counts, routed) in [
            (HOOK_VALID, true, false),
            (
                include_str!("../../fixtures/port_codex_roles/hook-prerequisites/routed.json"),
                true,
                true,
            ),
            (
                include_str!("../../fixtures/port_codex_roles/hook-prerequisites/empty.json"),
                false,
                false,
            ),
            (
                include_str!("../../fixtures/port_codex_roles/hook-prerequisites/withdrawn.json"),
                false,
                false,
            ),
        ] {
            put_hook(project, body);
            let output = run(project, &TOKEN_QUERY);
            assert!(
                !project.join(HOOK_MARKER).exists(),
                "tokens executed a hook handler"
            );
            if counts {
                assert_clean_tokens(&output, &[row]);
                assert_eq!(token_output_row(&output, row), expected);
            } else {
                assert_clean_tokens(&output, &[]);
            }
            if routed {
                let preview = run(project, &TOKEN_PREVIEW);
                assert_eq!(preview.status.code(), Some(0), "{}", stderr(&preview));
                assert_token_diagnostic(&stderr(&preview), "warning[WLH005 ", &["[alpha]", HOOK]);
            }
        }
        put_hook(project, HOOK_REJECTED);
        let preview = run(project, &TOKEN_PREVIEW);
        assert_eq!(preview.status.code(), Some(1), "{}", stderr(&preview));
        assert!(preview.stdout.is_empty());
        assert_token_diagnostic(&stderr(&preview), HOOK_FINDING.0, HOOK_FINDING.1);
        failing_tokens(&run(project, &TOKEN_QUERY), &[], &[HOOK_FINDING]);
    }
}

#[test]
fn tokens_reports_mixed_hook_failure_only_with_eligible_own_or_attempted_role() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_independent_beneficiary(project, "");
    put_hook(project, HOOK_VALID);
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    mixed_hook_pair(project, Some(REVIEWER_ROW), &[]);

    put_hook(project, HOOK_REJECTED);
    mixed_hook_pair(project, None, &[HOOK_FINDING]);
    let broken = "{{ missing_after_dispatch }}\n";
    write_token_fixture(project, PROCEDURE, format!("{ROLE_CALL}{broken}"));
    let site_failure = (
        WLT001,
        &["[alpha]", "codex", PROCEDURE, "undefined value"][..],
    );
    let attempted = mixed_hook_pair(project, None, &[site_failure, HOOK_FINDING]);

    write_token_fixture(project, PROCEDURE, broken);
    let without_attempt = mixed_hook_pair(project, None, &[]);
    assert_eq!(without_attempt.stdout, attempted.stdout);

    write_token_fixture(
        project,
        PROCEDURE,
        format!("{{% if false %}}{ROLE_CALL}{{% endif %}}{broken}"),
    );
    let inactive = mixed_hook_pair(project, None, &[]);
    assert_eq!(inactive.stdout, attempted.stdout);

    write_token_fixture(project, PROCEDURE, MISSING_CALL);
    mixed_hook_pair(
        project,
        None,
        &[(
            WLT001,
            &["[alpha]", "codex dispatch from", PROCEDURE, MISSING_ROLE],
        )],
    );
    write_token_fixture(project, PROCEDURE, "Plain procedure.\n");
    mixed_hook_pair(project, None, &[]);

    simple_role(project, "alpha", "local");
    put_hook(project, HOOK_VALID);
    mixed_hook_pair(project, Some(LOCAL_ROW), &[]);
    put_hook(project, HOOK_REJECTED);
    mixed_hook_pair(project, None, &[HOOK_FINDING]);
    put_hook(
        project,
        include_str!("../../fixtures/port_codex_roles/hook-prerequisites/multiple-rejections.json"),
    );
    mixed_hook_pair(
        project,
        None,
        &[
            HOOK_FINDING,
            (
                WLH006,
                &["[alpha] codex:", HOOK, "/hooks/SessionStart/0/hooks/0/once"],
            ),
        ],
    );
}
