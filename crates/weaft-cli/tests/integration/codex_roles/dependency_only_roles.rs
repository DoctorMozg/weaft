use super::*;

const RAW_VARIANT: &str = "plugins/alpha/skills/entry/references/payload##codex.bin";

const RAW_DESTINATION: &str = "plugins/alpha/skills/entry/references/payload.bin";

#[test]
fn filtered_preview_keeps_dependency_only_collision_when_roles_shadow() {
    let scratch = shadowed_role_project();
    let project = scratch.path();
    write_token_fixture(project, "plugins/beta/agents/nested.md", NESTED_ROLE_CLAIM);
    write_token_fixture(
        project,
        "plugins/beta/agents/nested-reviewer.md",
        NESTED_ROLE_CLAIM.replace("dependency-only.md/nested", "reviewer.md/nested"),
    );

    let output = run(project, &["preview", "--plugin", "alpha"]);
    let diagnostics = assert_dependency_only_role_collision(&output);
    let reviewer_collisions = diagnostics.lines().filter(|line| {
        line.starts_with("error[WLP015 duplicate]:")
            && line.contains("`plugins/beta/roles/reviewer.md`")
    });
    let genuine = reviewer_collisions
        .clone()
        .filter(|line| {
            line.contains(
                "`plugins/beta/roles/reviewer.md` is written as a file on `codex`, \
                 but `plugins/beta/roles/reviewer.md/nested.md` needs it as a directory",
            )
        })
        .count();
    assert!(
        genuine > 0,
        "missing reviewer file/directory collision: {diagnostics}"
    );
    assert_eq!(
        reviewer_collisions.count(),
        genuine,
        "shadowed reviewer produced a phantom collision: {diagnostics}"
    );
    assert_eq!(
        genuine, 1,
        "expected one reviewer file/directory collision: {diagnostics}"
    );
}

#[test]
fn tokens_ignores_incidental_root_error_in_roleless_packages() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    for (anchor, rows) in [
        (ENTRY_ROW, &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW][..]),
        ("hook", &[OTHER_ROW, INDEPENDENT_ROW][..]),
    ] {
        if anchor == "hook" {
            fs::remove_file(project.join(ENTRY)).unwrap();
            put_hook(project, HOOK_VALID);
        }
        write_token_fixture(project, PROCEDURE, "Procedure.\n");
        let clean = run(project, &ALPHA_DELTA);
        assert_clean_tokens(&clean, rows);
        write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
        let incidental = run(project, &ALPHA_DELTA);
        assert_eq!(incidental.status, clean.status, "{}", stderr(&incidental));
        assert_eq!(incidental.stdout, clean.stdout);
        assert_eq!(incidental.stderr, clean.stderr);
    }
}

#[test]
fn tokens_reports_only_the_requested_root_error_without_eligible_claims() {
    let scratch = token_probe();
    let project = scratch.path();
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW]);
    let first = "plugins/alpha/shared/first.md";
    let second = "plugins/alpha/shared/second.md";
    for (lookup, incidental) in [(first, second), (second, first)] {
        write_token_fixture(project, lookup, MISSING_CALL);
        write_token_fixture(project, incidental, BROKEN_ROOT);
        let output = run(project, &TOKEN_QUERY);
        failing_tokens(&output, &[ENTRY_ROW], &[(WLT001, &[lookup, "beta:absent"])]);
        assert_eq!(output.stdout, clean.stdout);
    }
}

#[test]
fn tokens_keeps_selected_raw_companion_collision_per_beneficiary() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    write_token_fixture(project, ENTRY, format!("{ENTRY_BODY}{ROLE_CALL}"));
    write_token_fixture(project, RAW_VARIANT, b"raw payload");
    let clean = run(project, &ALL_CODEX);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW],
    );

    let legacy = "plugins/alpha/assets/references/payload.bin";
    write_token_fixture(project, legacy, b"legacy payload");
    let rejected = run(project, &ALL_CODEX);
    let survivors = &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW];
    failing_tokens(
        &rejected,
        survivors,
        &[(
            "error[WLP015 ",
            &["codex", RAW_VARIANT, legacy, RAW_DESTINATION],
        )],
    );
    assert_surviving_token_rows(&rejected, &clean, survivors);
}

#[test]
fn tokens_raw_companion_size_keeps_inventory_and_build_bytes() {
    let scratch = token_probe();
    let project = scratch.path();
    let payload = b"\x00raw payload\xff";
    write_token_fixture(project, RAW_VARIANT, payload);
    let small = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&small, &[ENTRY_ROW]);
    let out = tempfile::tempdir().unwrap();
    let built = run(
        project,
        &[
            "build",
            "--target",
            "codex",
            "--plugin",
            "alpha",
            "--out",
            out.path().to_str().unwrap(),
        ],
    );
    assert!(built.status.success(), "{}", stderr(&built));
    assert_eq!(
        fs::read(out.path().join("codex").join(RAW_DESTINATION)).unwrap(),
        payload
    );

    fs::OpenOptions::new()
        .write(true)
        .open(project.join(RAW_VARIANT))
        .unwrap()
        .set_len(1024 * 1024)
        .unwrap();
    let larger = run(project, &TOKEN_QUERY);
    assert_eq!(larger.status, small.status);
    assert_eq!(larger.stderr, small.stderr);
    assert_eq!(larger.stdout, small.stdout);
}

#[test]
fn artifact_when_filters_dependency_role_candidates() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "when: 'host.id == \"claude-code\"'\n");
    write_token_fixture(
        project,
        "plugins/gamma/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Alternate reviewer.\nwhen: 'host.id == \"codex\"'\n---\nAlternate reviewer body.\n",
    );
    write_token_fixture(project, STEP, "{{ dispatch('reviewer') }}\n");

    let preview = run(project, &TOKEN_PREVIEW);
    assert!(preview.status.success(), "{}", stderr(&preview));
    let rendered = String::from_utf8(preview.stdout).unwrap();
    assert!(rendered.contains("Alternate reviewer body."), "{rendered}");
    assert!(!rendered.contains("Role body."), "{rendered}");
    assert_clean_tokens(
        &run(project, &TOKEN_QUERY),
        &[ENTRY_ROW, "[gamma] reviewer (subagent)"],
    );

    write_token_fixture(project, STEP, ROLE_CALL);
    for args in [TOKEN_PREVIEW, TOKEN_QUERY] {
        let output = run(project, &args);
        let diagnostics = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{diagnostics}");
        assert!(diagnostics.contains("beta:reviewer"), "{diagnostics}");
        if args == TOKEN_QUERY {
            assert_token_rows(&output, &[ENTRY_ROW]);
        }
    }
}

#[test]
fn artifact_when_gates_package_membership() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let plugin = project.join("plugins/delta/plugin.yaml");
    let yaml = fs::read_to_string(&plugin).unwrap();
    fs::write(
        plugin,
        format!("{yaml}parameters: {{ship: {{type: bool, default: false}}}}\n"),
    )
    .unwrap();
    let skill = project.join("plugins/delta/skills/other/SKILL.md");
    let markdown = fs::read_to_string(&skill).unwrap();
    fs::write(
        skill,
        markdown.replacen("---\n", "---\nwhen: params.ship\n", 1),
    )
    .unwrap();

    for ship in [false, true] {
        let out = tempfile::tempdir().unwrap();
        let param = format!("ship={ship}");
        let build = run(
            project,
            &[
                "build",
                "--param",
                &param,
                "--out",
                out.path().to_str().unwrap(),
            ],
        );
        assert!(build.status.success(), "{}", stderr(&build));
        let codex = out.path().join("codex");
        let marketplace =
            fs::read_to_string(codex.join(".agents/plugins/marketplace.json")).unwrap();
        let marketplace: serde_json::Value = serde_json::from_str(&marketplace).unwrap();
        let entries = marketplace["plugins"].as_array().unwrap();
        assert!(entries.iter().any(|entry| entry["name"] == "alpha"));
        assert_eq!(entries.iter().any(|entry| entry["name"] == "delta"), ship);
        assert_eq!(codex.join("plugins/delta").exists(), ship);
    }
}
