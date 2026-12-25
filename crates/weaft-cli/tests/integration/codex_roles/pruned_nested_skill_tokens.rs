use super::*;

#[test]
fn tokens_reports_nested_skill_when_pruned_file_before_after_or_below_dispatches_role() {
    let scratch = token_probe();
    let project = scratch.path();
    independent_followup(project);
    simple_role(project, "beta", "reviewer");
    let ordinary = [ENTRY_ROW, FOLLOWUP_ROW, SECOND_ROLE_ROW];
    let nested = "plugins/alpha/skills/entry/sub/SKILL.md";
    let discovery = (WLT001, &["[alpha]", "codex", nested, "nested SKILL.md"][..]);

    for companion in [
        "plugins/alpha/skills/entry/sub/0-before.md",
        "plugins/alpha/skills/entry/sub/z-after.md",
        "plugins/alpha/skills/entry/sub/deep/step.md",
    ] {
        write_token_fixture(project, nested, "Stray nested skill.\n");
        write_token_fixture(project, companion, "Plain companion.\n");
        let inert = run(project, &TOKEN_QUERY);
        assert_clean_tokens(&inert, &ordinary);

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

        fs::remove_dir_all(project.join("plugins/alpha/skills/entry/sub")).unwrap();
    }
}

#[test]
fn tokens_stays_quiet_for_inactive_or_other_host_dispatches_in_pruned_nested_skill() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    let nested = "plugins/alpha/skills/entry/sub/SKILL.md";
    for (path, body) in [
        (nested, "Stray nested skill.\n".to_owned()),
        (
            "plugins/alpha/skills/entry/sub/guarded.md",
            format!("---\nwhen: false\n---\n{ROLE_CALL}"),
        ),
        (
            "plugins/alpha/skills/entry/sub/branch.md",
            format!("{{% if false %}}{ROLE_CALL}{{% endif %}}\nPlain.\n"),
        ),
        (
            "plugins/alpha/skills/entry/sub/only##claude-code.md",
            ROLE_CALL.to_owned(),
        ),
        (
            "plugins/alpha/skills/entry/sub/overridden.md",
            ROLE_CALL.to_owned(),
        ),
        (
            "plugins/alpha/skills/entry/sub/overridden##codex.md",
            "Plain codex companion.\n".to_owned(),
        ),
        (
            "plugins/alpha/skills/entry/sub/cond-caller.md",
            "{% if false %}{% include 'sub/cond-part.md' %}{% endif %}\nPlain.\n".to_owned(),
        ),
        (
            "plugins/alpha/skills/entry/sub/cond-part.md",
            ROLE_CALL.to_owned(),
        ),
        (
            "plugins/alpha/skills/entry/sub/broken.md",
            "{{ undefined_without_dispatch }}\n".to_owned(),
        ),
    ] {
        write_token_fixture(project, path, body);
    }

    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW]);

    write_token_fixture(
        project,
        "plugins/alpha/skills/entry/sub/codex-only##codex.md",
        ROLE_CALL,
    );
    failing_tokens(
        &run(project, &TOKEN_QUERY),
        &[ENTRY_ROW],
        &[(WLT001, &["[alpha]", "codex", nested, "nested SKILL.md"])],
    );
}

#[test]
fn tokens_reports_transitive_include_pin_findings_and_respects_plugin_filter_in_pruned_subtree() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(
        project,
        "beta",
        "targets: {codex: {model: ' spaced pin '}}\n",
    );
    delta_role(project, false);
    let nested = "plugins/alpha/skills/entry/sub/SKILL.md";
    write_token_fixture(project, nested, "Stray nested skill.\n");
    write_token_fixture(
        project,
        "plugins/alpha/skills/entry/sub/step.md",
        "{% include 'sub/part.md' %}\n",
    );
    write_token_fixture(project, "plugins/alpha/skills/entry/sub/part.md", ROLE_CALL);

    let query = run(project, &TOKEN_QUERY);
    failing_tokens(
        &query,
        &[ENTRY_ROW],
        &[
            (WLT001, &["[alpha]", "codex", nested, "nested SKILL.md"]),
            (
                "warning[WLC017 ",
                &[
                    "[beta]",
                    "targets.codex.model",
                    "spaced pin",
                    "beneficiary `alpha`",
                    INVALID_ROLE_SOURCE,
                ],
            ),
        ],
    );

    let delta = ["tokens", "--target", "codex", "--plugin", "delta"];
    assert_clean_tokens(&run(project, &delta), &[OTHER_ROW, INDEPENDENT_ROW]);
}

#[cfg(unix)]
#[test]
fn tokens_reports_nested_skill_for_markdown_symlink_alias_to_pruned_file() {
    use std::os::unix::fs::symlink;

    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    let nested = "plugins/alpha/skills/entry/sub/SKILL.md";
    write_token_fixture(project, nested, "Stray nested skill.\n");
    write_token_fixture(
        project,
        "plugins/alpha/skills/entry/sub/body.txt",
        ROLE_CALL,
    );
    symlink(
        "sub/body.txt",
        project.join("plugins/alpha/skills/entry/alias.md"),
    )
    .unwrap();

    failing_tokens(
        &run(project, &TOKEN_QUERY),
        &[ENTRY_ROW],
        &[(WLT001, &["[alpha]", "codex", nested, "nested SKILL.md"])],
    );
}
