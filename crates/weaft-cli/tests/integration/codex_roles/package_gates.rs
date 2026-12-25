use super::*;

const CODEX_HEADER: &str = "OpenAI Codex (codex):";

const CLAUDE_HEADER: &str = "Claude Code (claude-code):";

fn token_host_section<'a>(output: &'a Output, heading: &str) -> &'a str {
    let report = std::str::from_utf8(&output.stdout).unwrap();
    let (_, section) = report
        .split_once(heading)
        .unwrap_or_else(|| panic!("{report}"));
    section.split_once("\n\n").expect(report).0
}

fn assert_multihost_parameter_parity(
    project: &Path,
    arg: &[&str],
    codex_only: &Output,
    valid: bool,
) {
    let selection = ["--plugin", "alpha", "--plugin", "delta"];
    let ordinary = run(
        project,
        &[&["tokens", "--target", "claude-code"][..], &selection, arg].concat(),
    );
    let both = run(project, &[&["tokens"][..], &selection, arg].concat());
    let report = std::str::from_utf8(&both.stdout).unwrap();
    assert!(report.starts_with(CODEX_HEADER), "{report}");
    assert_eq!(both.stderr, ordinary.stderr);
    assert_eq!(
        token_host_section(&both, CODEX_HEADER),
        token_host_section(codex_only, CODEX_HEADER)
    );

    let later = token_host_section(&both, CLAUDE_HEADER);
    assert_eq!(later, token_host_section(&ordinary, CLAUDE_HEADER));
    let mut rows = vec![INDEPENDENT_ROW, OTHER_ROW];
    if valid {
        assert_eq!(ordinary.status.code(), Some(0), "{}", stderr(&ordinary));
        assert_eq!(both.status.code(), Some(0), "{}", stderr(&both));
        assert!(both.stderr.is_empty());
        rows.insert(0, ENTRY_ROW);
    } else {
        assert_eq!(ordinary.status.code(), Some(1), "{}", stderr(&ordinary));
        assert_eq!(both.status.code(), Some(1), "{}", stderr(&both));
        let stable = stderr(&ordinary)
            .replace("\r\n", "\n")
            .replace("\n  x ", "\n  × ");
        assert_eq!(
            stable,
            "weaft::param::type_mismatch\n\n  × parameter `flag` expects a bool value, got `invalid`\n\n"
        );
    }
    assert_eq!(token_row_labels(later), rows, "{report}");
}

const BAD_VERSION: (&str, &[&str]) = (
    "error[WLP006 ",
    &["[alpha]", "`codex` manifest", "`version` `1.0`"],
);

const ROLE_COLLISION: (&str, &[&str]) = (
    "error[WLP015 ",
    &[
        "`codex`",
        "beneficiary `alpha`",
        "plugins/alpha/roles/reviewer.md",
        INVALID_ROLE_SOURCE,
        "plugins/gamma/agents/reviewer.md",
    ],
);

#[test]
fn tokens_keeps_a_shared_source_through_another_beneficiary_after_hook_rejection() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    simple_role(project, "beta", "secondary");
    delta_role(project, true);
    put_hook(project, HOOK_VALID);
    write_token_fixture(project, PROCEDURE, format!("{ROLE_CALL}{SECOND_CALL}"));
    let clean = run(project, &ALPHA_DELTA);
    assert_clean_tokens(
        &clean,
        &[
            ENTRY_ROW,
            OTHER_ROW,
            REVIEWER_ROW,
            SECOND_ROLE_ROW,
            INDEPENDENT_ROW,
        ],
    );

    put_hook(project, HOOK_REJECTED);
    let rejected = run(project, &ALPHA_DELTA);
    let survivors = [ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW];
    failing_tokens(&rejected, &survivors, &[HOOK_FINDING]);
    assert_surviving_token_rows(&rejected, &clean, &survivors);
}

#[test]
fn tokens_scopes_hook_only_root_precondition_and_preserves_exclusion_rules() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex, claude-code", MARKETPLACE);
    fs::remove_file(project.join(ENTRY)).unwrap();
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    put_hook(project, HOOK_REJECTED);
    let clean = run(project, &ALL_CODEX);
    assert_clean_tokens(&clean, &[OTHER_ROW, INDEPENDENT_ROW]);

    write_token_fixture(project, PROCEDURE, "Plain procedure.\n");
    failing_tokens(
        &run(project, &ALL_CODEX),
        &[OTHER_ROW, INDEPENDENT_ROW],
        &[HOOK_FINDING],
    );
    put_hook(project, HOOK_VALID);
    assert_same_token_query(&run(project, &ALL_CODEX), &clean);

    put_hook(project, HOOK_REJECTED);
    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        ALPHA_METADATA.replace("dependencies: [beta, gamma]\n", ""),
    );
    assert_same_token_query(&run(project, &ALL_CODEX), &clean);

    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        ALPHA_METADATA.replace("dependencies: [beta, gamma]", "dependencies: [gamma]"),
    );
    write_token_fixture(
        project,
        "plugins/gamma/plugin.yaml",
        "description: Roleless bridge.\ndependencies: [beta]\n",
    );
    assert_same_token_query(&run(project, &ALL_CODEX), &clean);

    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        format!("{ALPHA_METADATA}targets: {{supported: [claude-code]}}\n"),
    );
    assert_same_token_query(&run(project, &ALL_CODEX), &clean);
    write_token_fixture(project, ALPHA_MANIFEST, ALPHA_METADATA);
    put_hook(project, HOOK_REJECTED);
    let delta = ["tokens", "--target", "codex", "--plugin", "delta"];
    assert_same_token_query(&run(project, &delta), &clean);
    put_hook(project, r#"{"hooks":{"Stop":{}}}"#);
    let malformed = run(project, &delta);
    let report = stderr(&malformed).replace("\n  │ ", "");
    assert_eq!(malformed.status.code(), Some(1), "{report}");
    assert!(malformed.stdout.is_empty());
    for detail in ["weaft::hooks::source", HOOK, "/hooks/Stop"] {
        assert_eq!(report.matches(detail).count(), 1, "{report}");
    }
    assert!(!report.contains("WLH006"), "{report}");
}

#[test]
fn claude_tokens_ignores_a_selected_hook_rejected_by_preview() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex, claude-code", MARKETPLACE);
    let tokens = ["tokens", "--target", "claude-code", "--plugin", "alpha"];
    put_hook(project, HOOK_VALID);
    let valid = run(project, &tokens);
    assert_eq!(valid.status.code(), Some(0), "{}", stderr(&valid));
    assert!(valid.stderr.is_empty());
    assert_eq!(
        token_row_labels(token_host_section(&valid, CLAUDE_HEADER)),
        [ENTRY_ROW]
    );

    put_hook(
        project,
        include_str!("../../fixtures/port_codex_roles/hook-prerequisites/claude-rejected.json"),
    );
    let preview = run(
        project,
        &["preview", "--target", "claude-code", "--plugin", "alpha"],
    );
    let report = stderr(&preview);
    assert_eq!(preview.status.code(), Some(1), "{report}");
    assert!(preview.stdout.is_empty());
    assert_token_diagnostic(
        &report,
        WLH006,
        &[
            "[alpha]",
            "claude-code",
            HOOK,
            "/hooks/PostToolUse/0/hooks/0",
        ],
    );
    assert_same_token_query(&run(project, &tokens), &valid);
}

#[test]
fn flat_project_tokens_ignores_codex_hook_translation() {
    let flat = tempfile::tempdir().unwrap();
    write_token_fixture(
        flat.path(),
        "weaft.yaml",
        "name: flat-hooks\nversion: 0.1.0\ntargets: {supported: [codex]}\n",
    );
    write_token_fixture(flat.path(), "skills/entry.md", ENTRY_BODY);
    let without = run(flat.path(), &ALL_CODEX);
    assert_clean_tokens(&without, &["entry"]);
    write_token_fixture(flat.path(), "hooks/hooks.json", HOOK_REJECTED);
    assert_same_token_query(&run(flat.path(), &ALL_CODEX), &without);
}

#[test]
fn tokens_prefers_later_ordinary_parameter_error_over_codex_inventory_context() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex, claude-code", MARKETPLACE);
    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        format!("{ALPHA_METADATA}parameters: {{flag: {{type: bool, default: false}}}}\n"),
    );
    write_token_fixture(
        project,
        ENTRY,
        ENTRY_BODY.replace(
            "---\nEntry body.",
            "targets: {supported: [claude-code]}\n---\nEntry body.",
        ),
    );
    write_token_fixture(
        project,
        PROCEDURE,
        format!("{{% if params.flag %}}{ROLE_CALL}{{% endif %}}"),
    );
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    put_hook(project, HOOK_VALID);
    let valid = [&ALPHA_DELTA[..], &["--param", "flag=true"]].concat();
    assert_clean_tokens(
        &run(project, &valid),
        &[OTHER_ROW, INDEPENDENT_ROW, REVIEWER_ROW],
    );

    let disabled = ["--param", "flag=false"];
    let codex_only = run(project, &[&ALPHA_DELTA[..], &disabled].concat());
    assert_clean_tokens(&codex_only, &[OTHER_ROW, INDEPENDENT_ROW]);
    assert_multihost_parameter_parity(project, &disabled, &codex_only, true);

    put_hook(project, HOOK_REJECTED);
    let bad = ["--param", "flag=invalid"];
    let inventory = run(project, &[&ALPHA_DELTA[..], &bad].concat());
    assert_parameter_diagnostic(&inventory);
    assert_token_rows(&inventory, &[OTHER_ROW, INDEPENDENT_ROW]);
    let inventory_report = stderr(&inventory);
    let owner = inventory_report
        .lines()
        .find(|line| line.contains("[alpha]"))
        .unwrap_or_else(|| panic!("{inventory_report}"));
    assert!(
        owner
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|word| word == "codex"),
        "{inventory_report}"
    );
    assert!(!inventory_report.contains("[beta]"), "{inventory_report}");

    assert_multihost_parameter_parity(project, &bad, &inventory, false);

    delta_role(project, true);
    let inventory = run(project, &[&ALPHA_DELTA[..], &bad].concat());
    assert_parameter_diagnostic(&inventory);
    assert_eq!(stderr(&inventory), inventory_report);
    assert_token_rows(&inventory, &[OTHER_ROW, INDEPENDENT_ROW, REVIEWER_ROW]);
}

#[test]
fn tokens_applies_role_collision_and_package_field_gates_per_beneficiary() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    for (owner, name) in [
        ("alpha", "local"),
        ("beta", "reviewer"),
        ("gamma", "reviewer"),
        ("beta", "secondary"),
    ] {
        simple_role(project, owner, name);
    }
    for shared in [false, true] {
        delta_role(project, shared);
        let straight = format!("{ROLE_CALL}{SECOND_CALL}");
        write_token_fixture(project, STEP, &straight);
        let clean = run(project, &ALL_CODEX);
        assert_clean_tokens(
            &clean,
            &[
                ENTRY_ROW,
                OTHER_ROW,
                LOCAL_ROW,
                REVIEWER_ROW,
                SECOND_ROLE_ROW,
                INDEPENDENT_ROW,
            ],
        );
        let mut remaining = vec![ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW];
        if shared {
            remaining.push(REVIEWER_ROW);
        }
        let gamma_call = "{{ dispatch('gamma:reviewer') }}\n";
        for (first, second) in [(ROLE_CALL, gamma_call), (gamma_call, ROLE_CALL)] {
            write_token_fixture(project, STEP, format!("{first}{second}{SECOND_CALL}"));
            let rejected = run(project, &ALL_CODEX);
            failing_tokens(&rejected, &remaining, &[ROLE_COLLISION]);
            assert_surviving_token_rows(&rejected, &clean, &remaining);
        }
        write_token_fixture(project, STEP, &straight);
        for (metadata, finding) in [
            (ALPHA_METADATA.replace("1.0.0", "1.0"), BAD_VERSION),
            (
                ALPHA_METADATA.replace("description: Alpha package.\n", ""),
                MISSING_DESCRIPTION,
            ),
        ] {
            write_token_fixture(project, ALPHA_MANIFEST, metadata);
            let rejected = run(project, &ALL_CODEX);
            failing_tokens(&rejected, &remaining, &[finding]);
            assert_surviving_token_rows(&rejected, &clean, &remaining);
        }
        write_token_fixture(project, ALPHA_MANIFEST, ALPHA_METADATA);
    }
}
