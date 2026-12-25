use super::*;

const BETA_BOOLEAN: &str =
    "description: Beta source.\nparameters: {flag: {type: bool, default: false}}\n";

const INVALID_BOOLEAN: &str = "parameter `flag` expects a bool value, got `invalid`";

fn description_override_project(excludes_codex: bool) -> tempfile::TempDir {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex, claude-code", MARKETPLACE);
    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        format!("{ALPHA_METADATA}parameters: {{inactive: {{type: bool, default: false}}}}\n"),
    );
    let hosts = if excludes_codex {
        "  supported: [claude-code]\n"
    } else {
        ""
    };
    token_probe_role(
        project,
        "alpha",
        &format!(
            "targets:\n{hosts}  codex:\n    description: Direct description.\n    when:\n      inactive: {{description: Inactive description.}}\n"
        ),
    );
    scratch
}

fn assert_alpha_role_description(diagnostics: &str, field: &str) {
    let findings = description_findings(diagnostics, field);
    assert_eq!(
        findings.len(),
        1,
        "expected one {field} finding: {diagnostics}"
    );
    let context = if field == "description" {
        "(reviewer)"
    } else {
        "(reviewer → codex, plugins/alpha/agents/reviewer.md)"
    };
    assert_eq!(
        findings[0],
        format!(
            "warning[WLC003 field-not-represented]: [alpha] \
             weaft does not emit the authored `{field}` field for `codex` {context}"
        ),
        "{diagnostics}"
    );
}

fn assert_excluded_codex_description(field: &str) {
    let scratch = description_override_project(true);
    let diagnostics = [&["lint"][..], &["lint", "--plugin", "alpha"]].map(|args| {
        let output = run(scratch.path(), args);
        let report = stderr(&output);
        assert!(output.status.success(), "{args:?}: {report}");
        assert!(
            description_findings(&report, "description").is_empty(),
            "{args:?}: {report}"
        );
        report
    });
    for report in diagnostics {
        assert_alpha_role_description(&report, field);
    }
}

fn assert_filtered_shadowed_roles(command: &str) {
    let scratch = shadowed_role_project();
    let project = scratch.path();
    for path in [
        "plugins/beta/agents/reviewer.md",
        "plugins/beta/skills/entry/SKILL.md",
    ] {
        let source = fs::read_to_string(project.join(path)).unwrap();
        write_token_fixture(
            project,
            path,
            format!("{source}{{{{ excluded_beta_body }}}}\n"),
        );
    }
    let out = project.join("out");
    let mut args = vec![command, "--plugin", "alpha"];
    if command == "build" {
        args.extend(["--out", out.to_str().unwrap()]);
    }
    let output = run(project, &args);
    let diagnostics = stderr(&output);
    assert!(!diagnostics.contains("excluded_beta_body"), "{diagnostics}");
    assert!(!diagnostics.contains("WLP015"), "{diagnostics}");
    assert!(output.status.success(), "{diagnostics}");
    match command {
        "build" => {
            let codex = out.join("codex");
            assert_eq!(
                fs::read_to_string(codex.join("plugins/alpha/roles/local.md")).unwrap(),
                "local prompt.\n"
            );
            for path in [
                "plugins/beta",
                "plugins/gamma",
                ".agents/plugins/marketplace.json",
            ] {
                assert!(!codex.join(path).exists(), "unexpected {path}");
            }
        },
        "preview" => {
            let preview = String::from_utf8(output.stdout).unwrap();
            assert!(
                preview.contains("plugins/alpha/roles/local.md"),
                "{preview}"
            );
            for path in ["plugins/beta", "plugins/gamma", "marketplace.json"] {
                assert!(!preview.contains(path), "{preview}");
            }
        },
        "lint" => {
            assert_eq!(
                description_findings(&diagnostics, "description"),
                ["warning[WLC003 field-not-represented]: [alpha] \
                  weaft does not emit the authored `description` field for `codex` (local)"],
                "{diagnostics}"
            );
        },
        _ => unreachable!("unexpected command {command}"),
    }
}

#[test]
fn tokens_accounting_keeps_entry_dispatch_with_incidental_nested_skill() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, ENTRY, format!("{ENTRY_BODY}{ROLE_CALL}"));
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, REVIEWER_ROW]);

    write_token_fixture(
        project,
        "plugins/alpha/skills/entry/references/rejected/SKILL.md",
        "Inert companion.\n",
    );
    let actual = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&actual, &[ENTRY_ROW, REVIEWER_ROW]);
    assert_eq!(actual.stdout, clean.stdout);
}

#[cfg(unix)]
#[test]
fn tokens_live_d13_0099_reports_required_raw_variant_seen_only_by_partial_probe() {
    use std::os::unix::fs::symlink;

    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    let required = "plugins/alpha/skills/entry/body.txt";
    let alias = project.join("plugins/alpha/skills/entry/variants/raw##codex.txt");
    let nested = "plugins/alpha/skills/entry/retired/SKILL.md";
    write_token_fixture(project, required, "Required text.\n");
    write_token_fixture(
        project,
        ENTRY,
        format!("{ENTRY_BODY}{{% include 'body.txt' %}}{{{{ dispatch('alpha:local') }}}}\n"),
    );
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, LOCAL_ROW]);
    write_token_fixture(project, nested, "Unused nested skill.\n");
    assert_same_token_query(&run(project, &TOKEN_QUERY), &clean);

    fs::create_dir_all(alias.parent().unwrap()).unwrap();
    symlink("../body.txt", alias).unwrap();
    let partial = run(project, &TOKEN_QUERY);
    fs::remove_file(project.join(nested)).unwrap();
    let strict = run(project, &TOKEN_QUERY);
    let strict_report = stderr(&strict);
    assert_eq!(strict.status.code(), Some(1), "{strict_report}");
    assert_token_rows(&strict, &[]);
    for detail in ["weaft::compile::render", "WLP019", "raw variant"] {
        assert_eq!(strict_report.matches(detail).count(), 1, "{strict_report}");
    }

    failing_tokens(
        &partial,
        &[ENTRY_ROW],
        &[(
            WLP019,
            &["[alpha]", "codex", ENTRY, required, "raw variant templates"],
        )],
    );
    assert_surviving_token_rows(&partial, &clean, &[ENTRY_ROW]);
}

#[test]
fn tokens_live_d13_0099_prefers_filtered_ordinary_dispatch_parameter_diagnostic() {
    let scratch = token_probe();
    let project = scratch.path();
    write_token_fixture(project, "plugins/beta/plugin.yaml", BETA_BOOLEAN);
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    write_token_fixture(project, STEP, ROLE_CALL);
    let invalid = [&ALPHA_DELTA[..], &["--param", "flag=invalid"]].concat();
    let inventory_only = run(project, &invalid);
    assert_parameter_diagnostic(&inventory_only);
    assert_token_rows(&inventory_only, &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW]);

    write_token_fixture(project, ENTRY, format!("{ENTRY_BODY}{ROLE_CALL}"));
    let clean = run(project, &ALPHA_DELTA);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW],
    );
    let ordinary = run(project, &invalid);
    let survivors = [OTHER_ROW, INDEPENDENT_ROW];
    assert_eq!(ordinary.status.code(), Some(1), "{}", stderr(&ordinary));
    assert_token_rows(&ordinary, &survivors);
    assert_surviving_token_rows(&ordinary, &clean, &survivors);
    let report = stderr(&ordinary);
    let ordinary_text: String = report
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '│')
        .collect();
    for detail in [
        "weaft::compile::render",
        "template render failed for codex: entry",
        ENTRY,
        "parameters for beta:reviewer",
        INVALID_BOOLEAN,
    ] {
        assert_eq!(
            ordinary_text.matches(&detail.replace(' ', "")).count(),
            1,
            "{detail}: {report}",
        );
    }
    assert!(!report.contains("weaft::param::type_mismatch"), "{report}");
}

#[test]
fn tokens_live_d13_0099_reports_required_include_pruned_with_nested_skill() {
    let scratch = token_probe();
    let project = scratch.path();
    independent_followup(project);
    simple_role(project, "beta", "reviewer");
    let required = "plugins/alpha/skills/entry/retired/body.txt";
    write_token_fixture(project, required, "Required text.\n");
    write_token_fixture(
        project,
        ENTRY,
        format!("{ENTRY_BODY}{{% include 'retired/body.txt' %}}{ROLE_CALL}"),
    );
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, FOLLOWUP_ROW, REVIEWER_ROW, SECOND_ROLE_ROW],
    );

    let unused = "plugins/alpha/skills/entry/unused/SKILL.md";
    write_token_fixture(project, unused, "Inert nested skill.\n");
    assert_same_token_query(&run(project, &TOKEN_QUERY), &clean);

    let rejected = "plugins/alpha/skills/entry/retired/SKILL.md";
    fs::rename(project.join(unused), project.join(rejected)).unwrap();
    let query = run(project, &TOKEN_QUERY);
    let survivors = [ENTRY_ROW, FOLLOWUP_ROW, SECOND_ROLE_ROW];
    failing_tokens(
        &query,
        &survivors,
        &[(WLT001, &["[alpha]", "codex", rejected, "nested SKILL.md"])],
    );
    assert_surviving_token_rows(&query, &clean, &survivors);
}

#[test]
fn tokens_live_d13_0099_skips_root_validation_when_hook_leaves_no_anchor() {
    let scratch = token_probe();
    let project = scratch.path();
    fs::remove_file(project.join(ENTRY)).unwrap();
    write_token_fixture(project, "plugins/beta/plugin.yaml", BETA_BOOLEAN);
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    let survivors = [OTHER_ROW, INDEPENDENT_ROW];
    let invalid = [&ALPHA_DELTA[..], &["--param", "flag=invalid"]].concat();

    put_hook(project, HOOK_VALID);
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    let clean = run(project, &ALPHA_DELTA);
    assert_clean_tokens(&clean, &[OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW]);
    let bad_dependency = run(project, &invalid);
    assert_parameter_diagnostic(&bad_dependency);
    assert_token_rows(&bad_dependency, &survivors);

    write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
    assert_clean_tokens(&run(project, &ALPHA_DELTA), &survivors);
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    put_hook(project, HOOK_REJECTED);
    failing_tokens(&run(project, &ALPHA_DELTA), &survivors, &[HOOK_FINDING]);

    for body in [
        include_str!("../../fixtures/port_codex_roles/hook-prerequisites/withdrawn.json"),
        include_str!("../../fixtures/port_codex_roles/hook-prerequisites/empty.json"),
    ] {
        put_hook(project, body);
        write_token_fixture(project, PROCEDURE, ROLE_CALL);
        let no_anchor = run(project, &ALPHA_DELTA);
        assert_clean_tokens(&no_anchor, &survivors);
        assert_surviving_token_rows(&no_anchor, &clean, &survivors);
        assert_same_token_query(&run(project, &invalid), &no_anchor);
        write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
        assert_same_token_query(&run(project, &ALPHA_DELTA), &no_anchor);
    }
    assert!(!project.join(HOOK_MARKER).exists());
}

#[test]
fn tokens_attributes_hook_only_own_role_parameter_failure() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    fs::remove_file(project.join(ENTRY)).unwrap();
    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        format!("{ALPHA_METADATA}parameters: {{flag: {{type: bool, default: false}}}}\n"),
    );
    simple_role(project, "alpha", "local");
    put_hook(project, HOOK_VALID);

    let valid = [&TOKEN_QUERY[..], &["--param", "flag=true"]].concat();
    assert_clean_tokens(&run(project, &valid), &[LOCAL_ROW]);

    let invalid = [&TOKEN_QUERY[..], &["--param", "flag=invalid"]].concat();
    let valid_hook = run(project, &invalid);
    // A rejected translation would diagnose separately if coercion did not stop it first.
    put_hook(project, HOOK_REJECTED);
    let rejected_hook = run(project, &invalid);
    let reports = [&valid_hook, &rejected_hook].map(|rejected| {
        assert_parameter_diagnostic(rejected);
        assert_token_rows(rejected, &[]);
        stderr(rejected)
    });
    for diagnostics in reports {
        assert!(
            diagnostics
                .lines()
                .any(|line| line.contains("[alpha] codex")),
            "missing package and host: {diagnostics}"
        );
    }
}

#[test]
fn lint_reports_direct_description_on_a_role_that_excludes_codex() {
    assert_excluded_codex_description(DIRECT_DESCRIPTION);
}

#[test]
fn lint_reports_inactive_description_on_a_role_that_excludes_codex() {
    assert_excluded_codex_description(INACTIVE_DESCRIPTION);
}

#[test]
fn lint_reports_each_description_once_on_an_eligible_codex_role() {
    let scratch = description_override_project(false);
    for args in [&["lint"][..], &["lint", "--plugin", "alpha"]] {
        let output = run(scratch.path(), args);
        let diagnostics = stderr(&output);
        assert!(output.status.success(), "{args:?}: {diagnostics}");
        for field in ["description", DIRECT_DESCRIPTION, INACTIVE_DESCRIPTION] {
            assert_alpha_role_description(&diagnostics, field);
        }
    }
}

#[test]
fn full_build_accepts_shadowed_dependency_roles() {
    let scratch = shadowed_role_project();
    let project = scratch.path();
    let out = project.join("out");
    let output = run(project, &["build", "--out", out.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let codex = out.join("codex");
    for path in [
        "plugins/alpha/roles/local.md",
        "plugins/beta/roles/reviewer.md",
        "plugins/gamma/roles/reviewer.md",
        "plugins/gamma/roles/dependency-only.md",
        ".agents/plugins/marketplace.json",
    ] {
        assert!(codex.join(path).is_file(), "missing {path}");
    }
    assert!(!codex.join("plugins/beta/roles/dependency-only.md").exists());
}

#[test]
fn filtered_build_accepts_excluded_shadowed_role_reservations() {
    assert_filtered_shadowed_roles("build");
}

#[test]
fn filtered_preview_accepts_excluded_shadowed_role_reservations() {
    assert_filtered_shadowed_roles("preview");
}

#[test]
fn filtered_lint_accepts_excluded_shadowed_role_reservations() {
    assert_filtered_shadowed_roles("lint");
}

#[test]
fn filtered_preview_keeps_distinct_dependency_only_role_reservation() {
    let scratch = shadowed_role_project();
    let project = scratch.path();
    fs::remove_file(project.join("plugins/gamma/agents/reviewer.md")).unwrap();
    // Separate package roots do not overlap. Construct a file/directory conflict within beta.
    write_token_fixture(
        project,
        "plugins/beta/agents/reviewer.md",
        NESTED_ROLE_CLAIM,
    );

    let output = run(project, &["preview", "--plugin", "alpha"]);
    assert_dependency_only_role_collision(&output);
}
