use super::*;

fn reached_pin_advisories(diagnostics: &str) -> Vec<&str> {
    diagnostics
        .lines()
        .filter(|line| {
            line.contains("WLC017")
                && line.contains("[beta]")
                && line.contains("reached pin")
                && line.contains(INVALID_ROLE_SOURCE)
                && line.contains("beneficiary `alpha`")
        })
        .collect()
}

fn assert_failed_variant_dispatch(caller: &str, variant: &str) {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    write_token_fixture(project, variant, "Inert variant.\n");
    write_token_fixture(project, caller, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);

    write_token_fixture(
        project,
        caller,
        format!("{ROLE_CALL}{{% set file = 'scripts/demo##codex.sh' %}}{{% include file %}}\n"),
    );
    let preview = run(project, &TOKEN_PREVIEW);
    let query = run(project, &TOKEN_QUERY);
    assert_token_rows(&query, &[ENTRY_ROW]);
    for output in [&preview, &query] {
        let diagnostics = stderr(output);
        assert_token_diagnostic(
            &diagnostics,
            "error[WLP019 ",
            &["[alpha]", "codex", caller, variant, "raw variant templates"],
        );
        assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    }
}

fn assert_unused_role_leaves_discovery_out_of_tokens(companion: &Path, role_fields: &str) {
    let scratch = token_probe();
    let project = scratch.path();
    let path = project
        .join("plugins/alpha/skills/entry/references")
        .join(companion);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    if let Err(error) = fs::write(&path, "Inert companion.\n") {
        // APFS can reject invalid UTF-8 names before the CLI sees them.
        if cfg!(target_os = "macos")
            && companion.to_str().is_none()
            && error.raw_os_error() == Some(92)
        {
            return;
        }
        panic!(
            "could not create companion fixture {}: {error}",
            path.display()
        );
    }
    let no_role = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&no_role, &[ENTRY_ROW]);

    token_probe_role(project, "beta", role_fields);
    assert_same_token_query(&run(project, &TOKEN_QUERY), &no_role);
}

fn assert_lookup_failure(project: &Path, caller: &str, request: &str, lookup: &str) {
    write_token_fixture(
        project,
        caller,
        format!("{{{{ dispatch('{request}') }}}}\n"),
    );
    let output = run(project, &TOKEN_QUERY);
    let diagnostics = stderr(&output);
    assert_token_rows(&output, &[ENTRY_ROW]);
    assert_eq!(
        diagnostics.matches(lookup).count(),
        1,
        "{caller}: {diagnostics}"
    );
    let record = diagnostics
        .lines()
        .find(|line| line.contains(lookup))
        .unwrap();
    let message = record
        .strip_prefix("error[WLT001 render]: ")
        .unwrap_or_else(|| panic!("invalid lookup diagnostic: {record}"));
    for part in [caller, "codex dispatch from"] {
        assert!(message.contains(part), "missing {part:?}: {record}");
    }
    assert!(
        message.starts_with("[alpha] ") || message.contains("beneficiary `alpha`"),
        "missing beneficiary: {record}"
    );
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
}

fn assert_zero_eligible_claims_lookup(caller: &str) {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    write_token_fixture(project, caller, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);
    fs::remove_file(project.join(INVALID_ROLE_SOURCE)).unwrap();
    assert_lookup_failure(
        project,
        caller,
        "beta:reviewer",
        "unknown role \"beta:reviewer\"",
    );
}

fn assert_malformed_companion_and_pin_with_parameter(flag: &str, expected_rows: &[&str]) {
    let scratch = token_probe();
    let project = scratch.path();
    write_independent_beneficiary(
        project,
        "parameters: {flag: {type: bool, default: false}}\n",
    );
    token_probe_role(
        project,
        "beta",
        "targets: {codex: {model: ' spaced pin '}}\n",
    );
    let skill = ENTRY_BODY.replace("Entry body.\n", ROLE_CALL);
    write_token_fixture(project, ENTRY, skill);
    let malformed = "plugins/alpha/skills/entry/scripts/demo##unknown.sh";
    write_token_fixture(project, malformed, "Inert fixture.\n");

    let query = [&TOKEN_QUERY[..], &["--plugin", "delta", "--param", flag]].concat();
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    assert_token_rows(&output, expected_rows);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert_eq!(
        diagnostics.matches("weaft::param::type_mismatch").count(),
        usize::from(flag == "flag=bad"),
        "{diagnostics}"
    );
    if flag == "flag=bad" {
        assert_eq!(
            diagnostics
                .matches("parameter `flag` expects a bool value, got `bad`")
                .count(),
            1,
            "{diagnostics}"
        );
    }
    assert_token_diagnostic(
        &diagnostics,
        "warning[WLC017 ",
        &[
            "[beta]",
            "targets.codex.model",
            "spaced pin",
            "beneficiary `alpha`",
            INVALID_ROLE_SOURCE,
        ],
    );
    assert_token_diagnostic(
        &diagnostics,
        "error[WLP019 ",
        &["[alpha]", "`codex`", malformed, "unknown variant host"],
    );
}

#[test]
fn tokens_keeps_reached_pin_when_companion_name_blocks_publication_render() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let role = project.join(INVALID_ROLE_SOURCE);
    let authored = fs::read_to_string(&role)
        .unwrap()
        .replace("model: default-model", "model: ' reached pin '");
    fs::write(role, authored).unwrap();
    let query = ["tokens", "--target", "codex", "--plugin", "alpha"];
    let control = run(project, &query);
    let diagnostics = stderr(&control);
    assert!(control.status.success(), "{diagnostics}");
    assert_eq!(
        reached_pin_advisories(&diagnostics).len(),
        1,
        "{diagnostics}"
    );
    let rows = String::from_utf8_lossy(&control.stdout);
    let entry = rows
        .lines()
        .find(|line| line.contains("[alpha] entry:"))
        .expect("entry row");
    assert!(rows.contains("[beta] reviewer (subagent):"), "{rows}");

    let scripts = project.join("plugins/alpha/skills/entry/scripts");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(scripts.join("demo##unknown.sh"), "inert fixture\n").unwrap();
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    let rows = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        reached_pin_advisories(&diagnostics).len(),
        1,
        "{diagnostics}"
    );
    assert!(rows.lines().any(|line| line == entry), "{rows}");
    assert!(!rows.contains("(subagent)"), "{rows}");
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert!(
        diagnostics
            .lines()
            .any(|line| line.starts_with("error[WLP019 ")
                && line.contains("[alpha]")
                && line.contains("scripts/demo##unknown.sh")),
        "{diagnostics}"
    );
}

#[test]
fn tokens_keeps_variant_error_after_companion_dispatch() {
    assert_failed_variant_dispatch(STEP, "plugins/alpha/skills/entry/scripts/demo##codex.sh");
}

#[test]
fn tokens_keeps_variant_error_after_root_markdown_dispatch() {
    assert_failed_variant_dispatch(PROCEDURE, "plugins/alpha/scripts/demo##codex.sh");
}

#[test]
fn tokens_ignores_nested_skill_discovery_with_an_eligible_unused_role() {
    assert_unused_role_leaves_discovery_out_of_tokens(Path::new("SKILL.md"), "");
}

#[test]
fn tokens_ignores_nested_skill_discovery_with_a_host_excluded_role() {
    assert_unused_role_leaves_discovery_out_of_tokens(
        Path::new("SKILL.md"),
        "targets: {supported: [claude-code]}\n",
    );
}

#[cfg(unix)]
#[test]
fn tokens_ignores_non_utf8_companion_discovery_with_an_eligible_unused_role() {
    assert_unused_role_leaves_discovery_out_of_tokens(non_utf8_companion(), "");
}

#[cfg(unix)]
#[test]
fn tokens_ignores_non_utf8_companion_discovery_with_a_host_excluded_role() {
    assert_unused_role_leaves_discovery_out_of_tokens(
        non_utf8_companion(),
        "targets: {supported: [claude-code]}\n",
    );
}

#[test]
fn tokens_keeps_an_independent_beneficiary_when_a_companion_role_is_invalid() {
    let scratch = token_probe();
    let project = scratch.path();
    write_independent_beneficiary(project, "");
    write_token_fixture(
        project,
        "plugins/delta/agents/independent.md",
        "---\nname: independent\ndescription: Independent role.\n---\nIndependent role.\n",
    );
    write_token_fixture(project, STEP, ROLE_CALL);
    token_probe_role(project, "beta", "");
    let query = [&TOKEN_QUERY[..], &["--plugin", "delta"]].concat();
    assert_clean_tokens(
        &run(project, &query),
        &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW],
    );

    token_probe_role(
        project,
        "beta",
        "targets: {codex: {when: {ghost: {model: invalid}}}}\n",
    );
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    assert_token_rows(&output, &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW]);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert_token_diagnostic(
        &diagnostics,
        "error[WLC016 ",
        &[
            "[beta]",
            "targets.codex.when.ghost",
            "beneficiary `alpha`",
            INVALID_ROLE_SOURCE,
        ],
    );
}

#[test]
fn tokens_reports_missing_role_requested_by_a_companion_with_eligible_claims() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    write_token_fixture(project, STEP, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);
    assert_lookup_failure(
        project,
        STEP,
        "beta:unknown-reviewer",
        "unknown role \"beta:unknown-reviewer\"",
    );
}

#[test]
fn tokens_reports_ambiguous_role_requested_by_a_companion() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    token_probe_role(project, "gamma", "");
    write_token_fixture(project, STEP, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);
    assert_lookup_failure(
        project,
        STEP,
        "reviewer",
        "ambiguous role \"reviewer\": beta:reviewer, gamma:reviewer",
    );
}

#[test]
fn tokens_reports_host_excluded_role_requested_by_a_companion() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "gamma", "");
    token_probe_role(project, "beta", "");
    write_token_fixture(project, STEP, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);
    token_probe_role(project, "beta", "targets: {supported: [claude-code]}\n");
    assert_lookup_failure(
        project,
        STEP,
        "beta:reviewer",
        "role \"beta:reviewer\" is excluded for codex",
    );
}

#[test]
fn tokens_reports_companion_lookup_with_zero_eligible_claims() {
    assert_zero_eligible_claims_lookup(STEP);
}

#[test]
fn tokens_reports_root_markdown_lookup_with_zero_eligible_claims() {
    assert_zero_eligible_claims_lookup(PROCEDURE);
}

#[test]
fn tokens_ignores_a_companion_template_error_without_dispatch() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    let control = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&control, &[ENTRY_ROW]);
    write_token_fixture(project, STEP, "{{ absent_companion_value }}\n");
    assert_same_token_query(&run(project, &TOKEN_QUERY), &control);
}

#[test]
fn tokens_keeps_companion_and_pin_diagnostics_with_valid_later_parameter() {
    assert_malformed_companion_and_pin_with_parameter("flag=false", &[ENTRY_ROW, OTHER_ROW]);
}

#[test]
fn tokens_keeps_companion_and_pin_diagnostics_with_rejected_later_parameter() {
    assert_malformed_companion_and_pin_with_parameter("flag=bad", &[ENTRY_ROW]);
}

#[test]
fn tokens_keeps_an_independent_role_when_a_sibling_skill_has_a_discovery_failure() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    write_token_fixture(
        project,
        "plugins/alpha/skills/followup/SKILL.md",
        format!(
            "---\nname: followup\ndescription: Independently dispatches a role.\n---\n{ROLE_CALL}"
        ),
    );
    let nested = "plugins/alpha/skills/entry/references/SKILL.md";
    let note = "plugins/alpha/skills/entry/references/note.md";
    write_token_fixture(project, note, "Inert companion.\n");
    let control = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&control, &[ENTRY_ROW, "[alpha] followup", REVIEWER_ROW]);

    fs::rename(project.join(note), project.join(nested)).unwrap();
    assert_same_token_query(&run(project, &TOKEN_QUERY), &control);
}

#[test]
fn tokens_omits_a_role_when_its_dispatching_companion_cannot_read_an_include() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    let input = "plugins/alpha/skills/entry/references/required.j2";
    write_token_fixture(
        project,
        STEP,
        format!("{ROLE_CALL}{{% include 'references/required.j2' %}}\n"),
    );
    write_token_fixture(project, input, "Readable include.\n");
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);

    write_token_fixture(project, input, [0xff]);
    let output = run(project, &TOKEN_QUERY);
    let diagnostics = stderr(&output);
    assert_token_rows(&output, &[ENTRY_ROW]);
    assert_token_diagnostic(
        &diagnostics,
        "error[WLT001 ",
        &["[alpha]", "codex", STEP, "could not read template"],
    );
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
}
