use super::*;

const REQUIRED_INDEX: (&str, &[&str]) = ("error[WLP007 ", &["codex", "marketplace"]);

const ROOT_UNDEFINED: (&str, &[&str]) =
    (WLT001, &["[alpha]", "codex", PROCEDURE, "undefined value"]);

#[test]
fn tokens_keeps_marketplace_gate_host_wide_and_omits_it_for_filtered_queries() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, STEP, ROLE_CALL);
    for shared in [false, true] {
        delta_role(project, shared);
        token_manifest(project, "codex", MARKETPLACE);
        let rows = [ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW];
        let clean = run(project, &ALL_CODEX);
        assert_clean_tokens(&clean, &rows);
        let filtered = run(project, &ALPHA_DELTA);
        assert_clean_tokens(&filtered, &rows);
        let invalid = MARKETPLACE.replace("local-market", "Invalid_Market");
        for (index, code, parts) in [
            (
                invalid.as_str(),
                "error[WLP006 ",
                &["`codex` index", "`marketplace.name` `Invalid_Market`"][..],
            ),
            ("", "error[WLP007 ", &["codex", "marketplace"][..]),
        ] {
            token_manifest(project, "codex", index);
            let rejected = run(project, &ALL_CODEX);
            failing_tokens(&rejected, &[ENTRY_ROW, OTHER_ROW], &[(code, parts)]);
            assert_surviving_token_rows(&rejected, &clean, &[ENTRY_ROW, OTHER_ROW]);
            assert_same_token_query(&run(project, &ALPHA_DELTA), &filtered);
        }
    }
}

#[test]
fn tokens_leaves_unrelated_package_metadata_quiet_with_or_without_an_index() {
    let scratch = token_probe();
    let project = scratch.path();
    let incomplete = ALPHA_METADATA.replace("description: Alpha package.\n", "");
    write_token_fixture(project, ALPHA_MANIFEST, &incomplete);
    simple_role(project, "beta", "reviewer");
    write_independent_beneficiary(project, "");
    let ordinary_rows = [ENTRY_ROW, OTHER_ROW];
    let without_index = run(project, &ALL_CODEX);
    assert_clean_tokens(&without_index, &ordinary_rows);

    token_manifest(project, "codex", MARKETPLACE);
    let valid_index = run(project, &ALL_CODEX);
    assert_same_token_query(&valid_index, &without_index);
    simple_role(project, "delta", "independent");
    let independent = run(project, &ALL_CODEX);
    assert_clean_tokens(&independent, &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW]);
    assert_delta_role_only_adds_its_row(&independent, &valid_index);

    token_manifest(project, "codex", "");
    let missing = run(project, &ALL_CODEX);
    failing_tokens(&missing, &ordinary_rows, &[REQUIRED_INDEX]);
    assert_surviving_token_rows(&missing, &valid_index, &ordinary_rows);
    assert_same_token_query(&run(project, &ALPHA_DELTA), &independent);
}

#[test]
fn tokens_validates_relevant_package_even_if_a_reached_role_does_not_finalize() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    let ordinary_rows = [ENTRY_ROW, OTHER_ROW];
    let rows = [ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW];
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    let clean = run(project, &ALL_CODEX);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW],
    );

    let incomplete = ALPHA_METADATA.replace("description: Alpha package.\n", "");
    write_token_fixture(project, ALPHA_MANIFEST, &incomplete);
    let attempted = format!("{ROLE_CALL}{BROKEN_ROOT}");
    write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
    let unrelated = run(project, &ALL_CODEX);
    assert_clean_tokens(&unrelated, &rows);
    assert_surviving_token_rows(&unrelated, &clean, &rows);

    write_token_fixture(project, PROCEDURE, &attempted);
    let relevant = run(project, &ALL_CODEX);
    failing_tokens(&relevant, &rows, &[ROOT_UNDEFINED, MISSING_DESCRIPTION]);
    assert_eq!(relevant.stdout, unrelated.stdout);
    write_token_fixture(project, ALPHA_MANIFEST, ALPHA_METADATA);
    let complete = run(project, &ALL_CODEX);
    failing_tokens(&complete, &rows, &[ROOT_UNDEFINED]);
    assert_eq!(complete.stdout, relevant.stdout);

    fs::remove_file(project.join("plugins/delta/agents/independent.md")).unwrap();
    token_manifest(project, "codex", "");
    write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
    let unrelated = run(project, &ALL_CODEX);
    assert_clean_tokens(&unrelated, &ordinary_rows);
    assert_surviving_token_rows(&unrelated, &clean, &ordinary_rows);

    write_token_fixture(project, PROCEDURE, attempted);
    let relevant = run(project, &ALL_CODEX);
    failing_tokens(&relevant, &ordinary_rows, &[ROOT_UNDEFINED, REQUIRED_INDEX]);
    assert_eq!(relevant.stdout, unrelated.stdout);
    let filtered = run(project, &ALPHA_DELTA);
    failing_tokens(&filtered, &ordinary_rows, &[ROOT_UNDEFINED]);
    assert_eq!(filtered.stdout, relevant.stdout);
}

#[test]
fn tokens_failed_entry_requires_a_separate_anchor_for_own_and_reached_roles() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    delta_role(project, false);
    assert_clean_tokens(
        &run(project, &ALPHA_DELTA),
        &[
            ENTRY_ROW,
            OTHER_ROW,
            LOCAL_ROW,
            REVIEWER_ROW,
            INDEPENDENT_ROW,
        ],
    );
    write_token_fixture(
        project,
        ENTRY,
        format!("{ENTRY_BODY}{{{{ missing_entry_input }}}}"),
    );
    for backup in [false, true] {
        let mut rows = vec![OTHER_ROW, INDEPENDENT_ROW];
        if backup {
            independent_followup(project);
            rows.extend([FOLLOWUP_ROW, SECOND_ROLE_ROW, LOCAL_ROW, REVIEWER_ROW]);
        }
        let result = run(project, &ALPHA_DELTA);
        assert_eq!(result.status.code(), Some(1), "{}", stderr(&result));
        assert_token_rows(&result, &rows);
        let diagnostics = stderr(&result);
        for detail in [
            "weaft::compile::render",
            "template render failed for codex: entry",
            "undefined value",
        ] {
            assert!(diagnostics.contains(detail), "{diagnostics}");
        }
        assert!(!diagnostics.contains("WLP"), "{diagnostics}");
    }
}

#[test]
fn tokens_rejects_malformed_companion_filename_with_no_eligible_roles() {
    let scratch = token_probe();
    let project = scratch.path();
    let valid = "plugins/alpha/skills/entry/scripts/lesson##codex.sh";
    let invalid = "plugins/alpha/skills/entry/scripts/lesson##unknown.sh";
    write_token_fixture(project, valid, "Inert variant.\n");
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW]);
    fs::rename(project.join(valid), project.join(invalid)).unwrap();
    let malformed = run(project, &TOKEN_QUERY);
    failing_tokens(
        &malformed,
        &[ENTRY_ROW],
        &[(
            WLP019,
            &["[alpha]", "`codex`", invalid, "unknown variant host"],
        )],
    );
    assert_eq!(malformed.stdout, clean.stdout);
}

#[test]
fn tokens_keeps_mixed_hook_quiet_when_companion_render_fails_without_attempt() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_independent_beneficiary(project, "");
    let broken = "{{ missing_after_dispatch }}\n";
    put_hook(project, HOOK_VALID);
    write_token_fixture(project, STEP, ROLE_CALL);
    mixed_hook_pair(project, Some(REVIEWER_ROW), &[]);
    put_hook(project, HOOK_REJECTED);
    write_token_fixture(project, STEP, format!("{ROLE_CALL}{broken}"));
    let attempted = mixed_hook_pair(
        project,
        None,
        &[
            (WLT001, &["[alpha]", "codex", STEP, "undefined value"]),
            HOOK_FINDING,
        ],
    );

    write_token_fixture(project, STEP, broken);
    let without_attempt = mixed_hook_pair(project, None, &[]);
    assert_eq!(without_attempt.stdout, attempted.stdout);

    write_token_fixture(
        project,
        STEP,
        format!("{{% if false %}}{ROLE_CALL}{{% endif %}}{broken}"),
    );
    let inactive = mixed_hook_pair(project, None, &[]);
    assert_eq!(inactive.stdout, attempted.stdout);
}

#[test]
fn tokens_requires_an_admitted_anchor_before_validating_package_or_marketplace() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    let valid = "plugins/alpha/skills/entry/scripts/anchor##codex.sh";
    let invalid = "plugins/alpha/skills/entry/scripts/anchor##unknown.sh";
    write_token_fixture(project, valid, "Inert variant.\n");
    token_manifest(project, "codex", MARKETPLACE);
    let clean = run(project, &ALL_CODEX);
    assert_clean_tokens(&clean, &[ENTRY_ROW, LOCAL_ROW]);

    let incomplete = ALPHA_METADATA.replace("description: Alpha package.\n", "");
    for (metadata, index, gate) in [
        (incomplete.as_str(), MARKETPLACE, MISSING_DESCRIPTION),
        (ALPHA_METADATA, "", REQUIRED_INDEX),
    ] {
        write_token_fixture(project, ALPHA_MANIFEST, metadata);
        token_manifest(project, "codex", index);
        fs::rename(project.join(valid), project.join(invalid)).unwrap();

        let without_anchor = run(project, &ALL_CODEX);
        failing_tokens(
            &without_anchor,
            &[ENTRY_ROW],
            &[(
                WLP019,
                &["[alpha]", "`codex`", invalid, "unknown variant host"],
            )],
        );
        assert_surviving_token_rows(&without_anchor, &clean, &[ENTRY_ROW]);

        fs::rename(project.join(invalid), project.join(valid)).unwrap();
        let with_anchor = run(project, &ALL_CODEX);
        failing_tokens(&with_anchor, &[ENTRY_ROW], &[gate]);
        assert_eq!(with_anchor.stdout, without_anchor.stdout);
    }
}

#[test]
fn tokens_accounting_reports_dependency_parameter_error_once_for_its_owner() {
    let scratch = token_probe();
    let project = scratch.path();
    write_independent_beneficiary(project, "dependencies: [beta]\n");
    write_token_fixture(
        project,
        "plugins/beta/plugin.yaml",
        "description: Beta source.\nparameters: {flag: {type: bool, default: false}}\n",
    );
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, STEP, ROLE_CALL);
    write_token_fixture(project, "plugins/delta/shared/procedure.md", ROLE_CALL);

    let clean = run(project, &ALPHA_DELTA);
    assert_clean_tokens(&clean, &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW]);

    let query = [&ALPHA_DELTA[..], &["--param", "flag=invalid"]].concat();
    let rejected = run(project, &query);
    assert_token_rows(&rejected, &[ENTRY_ROW, OTHER_ROW]);
    assert_surviving_token_rows(&rejected, &clean, &[ENTRY_ROW, OTHER_ROW]);
    assert_parameter_diagnostic(&rejected);
    let diagnostics = stderr(&rejected);
    assert!(
        diagnostics
            .lines()
            .any(|line| line.contains("[beta]") && line.contains("codex")),
        "{diagnostics}"
    );
}
