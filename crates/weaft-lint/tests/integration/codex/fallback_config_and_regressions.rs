use super::*;

#[cfg(not(windows))]
#[test]
fn unix_fallback_allows_colon_and_backslash() {
    let tree = codex_repo();
    tree.file(
        ".codex/config.toml",
        r"
project_doc_max_bytes = 4
project_doc_fallback_filenames = ['team:notes.md', 'team\draft.md']
",
    );
    tree.file("a/team:notes.md", "Too large");
    tree.file("b/team\\draft.md", "Too large");

    let scan = lint(&tree, &[], 1);
    assert_eq!(findings(&scan, CHAIN).len(), 2);
    assert_eq!(paths(&scan), ["a/team:notes.md", "b/team\\draft.md"]);
}

#[test]
fn fallback_does_not_infer_codex_or_make_non_codex_scan_nonempty() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(
        ".codex/config.toml",
        "project_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    tree.file("TEAM.md", "Too large");

    for config in ["", "version = 1\nhosts = [\"claude-code\"]\n"] {
        if !config.is_empty() {
            tree.file("weaft-lint.toml", config);
        }
        let failure = lint(&tree, &[], 2);
        assert!(
            failure["error"]["message"]
                .as_str()
                .unwrap()
                .contains("no files found")
        );
        let scan = lint(&tree, &["--allow-empty"], 0);
        assert!(paths(&scan).is_empty());
        assert!(findings(&scan, CHAIN).is_empty());
    }
}

#[test]
fn invalid_toml_warns_and_uses_next_layer() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4\n"),
    );
    tree.file(".codex/config.toml", "project_doc_max_bytes = [\n");
    tree.file("AGENTS.md", "keep");

    let scan = lint(&tree, &[], 0);
    finding(&scan, INVALID_CONFIG, ".codex/config.toml", "warning");
    assert!(findings(&scan, CHAIN).is_empty());

    tree.file("AGENTS.md", "Too large");
    let scan = lint(&tree, &[], 1);
    finding(&scan, INVALID_CONFIG, ".codex/config.toml", "warning");
    finding(&scan, CHAIN, "AGENTS.md", "error");
}

#[test]
fn invalid_cap_keeps_its_valid_fallback_list() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"OTHER.md\"]\n"),
    );
    tree.file(
        ".codex/config.toml",
        "project_doc_max_bytes = -1\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    tree.file("TEAM.md", "Too large");
    tree.file("OTHER.md", "keep");

    let scan = lint(&tree, &[], 1);
    let warning = finding(&scan, INVALID_CONFIG, ".codex/config.toml", "warning");
    assert!(
        warning["message"]
            .as_str()
            .unwrap()
            .contains("project_doc_max_bytes")
    );
    finding(&scan, CHAIN, "TEAM.md", "error");
    assert_eq!(paths(&scan), ["TEAM.md"]);
}

#[test]
fn invalid_fallback_list_keeps_its_valid_cap_and_inherits_parent_fallback() {
    let tree = codex_repo();
    tree.file(
        ".codex/config.toml",
        "project_doc_max_bytes = 12\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    tree.file(
        "sub/.codex/config.toml",
        "project_doc_max_bytes = 4\nproject_doc_fallback_filenames = \"bad\"\n",
    );
    tree.file("sub/TEAM.md", "Too large");

    let scan = lint(&tree, &[], 1);
    let warning = finding(&scan, INVALID_CONFIG, "sub/.codex/config.toml", "warning");
    assert!(
        warning["message"]
            .as_str()
            .unwrap()
            .contains("project_doc_fallback_filenames")
    );
    finding(&scan, CHAIN, "sub/TEAM.md", "error");
    assert_eq!(paths(&scan), ["sub/TEAM.md"]);
}

#[test]
fn exact_rule_level_overrides_disabled_budget_category() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "a".repeat(40 * KIB));
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[rules]\nWLB = \"off\"\n"),
    );
    assert!(findings(&lint(&tree, &[], 0), CHAIN).is_empty());

    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[rules]\nWLB = \"off\"\nWLB004 = \"error\"\n"),
    );

    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "AGENTS.md", "error");
    let budget_rules: Vec<_> = scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|finding| finding["rule"].as_str())
        .filter(|rule| rule.starts_with("WLB"))
        .collect();
    assert_eq!(budget_rules, [CHAIN]);

    tree.cmd()
        .assert()
        .code(1)
        .stdout(predicate::str::contains("error[WLB004 codex-chain-size]"));
}

#[test]
fn regression_visible_config_reports_overflow_when_its_candidate_is_excluded() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}exclude = [\"sub/AGENTS.md\"]\n"),
    );
    tree.file("AGENTS.md", "12345");
    tree.file("sub/AGENTS.md", "Excluded instructions.");
    tree.file("sub/.codex/config.toml", "project_doc_max_bytes = 4\n");

    let scan = lint(&tree, &[], 1);
    let error = finding(&scan, CHAIN, "sub/.codex/config.toml", "error");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("total 27 bytes with a 4-byte limit"));
    assert!(message.contains("truncated `AGENTS.md`"));
    assert!(message.contains("skipped `sub/AGENTS.md`"));
    assert_eq!(paths(&scan), ["AGENTS.md"]);
}

#[test]
fn regression_empty_scan_retains_malformed_codex_config_warning_in_text() {
    let tree = codex_repo();
    tree.file(".codex/config.toml", "project_doc_max_bytes = [\n");

    tree.cmd()
        .assert()
        .code(2)
        .stdout(predicate::str::contains(
            "warning[WLS005 codex-config-invalid]",
        ))
        .stdout(predicate::str::contains("  --> .codex/config.toml"))
        .stderr(predicate::str::contains("no files found"));

    let json = lint(&tree, &[], 2);
    assert_eq!(json.as_object().unwrap().len(), 2);
    assert_eq!(json["version"], 1);
    assert_eq!(json["error"].as_object().unwrap().len(), 1);
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no files found")
    );
}

#[test]
fn regression_external_markerless_scan_prunes_dist_beneath_unrelated_host_dir() {
    let tree = markerless_tree();
    tree.git_dir("caller");
    tree.file(
        "caller/weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n"),
    );
    let scratch = "other/.claude/worktrees/scratch";
    tree.file(&format!("{scratch}/AGENTS.md"), "Scratch instructions.");
    tree.file(&format!("{scratch}/dist/TEAM.md"), "a".repeat(40 * KIB));

    let output = tree
        .cmd()
        .current_dir(tree.path().join("caller"))
        .arg(format!("../{scratch}"))
        .args(["--format", "json"])
        .assert()
        .success();
    let scan = serde_json::from_slice(&output.get_output().stdout).unwrap();
    assert!(findings(&scan, CHAIN).is_empty());
    assert_eq!(paths(&scan), [format!("../{scratch}/AGENTS.md")]);
}

#[test]
fn regression_overlapping_external_walks_are_independent_of_input_order() {
    let tree = markerless_tree();
    tree.git_dir("caller");
    tree.file(
        "caller/weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n"),
    );
    let scratch = "other/.claude/worktrees/scratch";
    tree.file(&format!("{scratch}/AGENTS.md"), "Scratch instructions.");
    tree.file(&format!("{scratch}/dist/TEAM.md"), "a".repeat(40 * KIB));
    let explicit_scratch = format!("../{scratch}");
    let fallback = format!("{explicit_scratch}/dist/TEAM.md");

    let scan = |inputs: [&str; 2]| -> Value {
        let output = tree
            .cmd()
            .current_dir(tree.path().join("caller"))
            .args(inputs)
            .args(["--format", "json"])
            .assert()
            .code(1);
        serde_json::from_slice(&output.get_output().stdout).unwrap()
    };

    let broad_first = scan(["../other", &explicit_scratch]);
    finding(&broad_first, CHAIN, &fallback, "error");
    assert_eq!(
        paths(&broad_first),
        [format!("{explicit_scratch}/AGENTS.md"), fallback]
    );

    let scratch_first = scan([&explicit_scratch, "../other"]);
    assert_eq!(scratch_first, broad_first);
}

#[cfg(unix)]
#[test]
fn review_repair_aliased_directory_obeys_installed_exclusions() {
    let tree = Project::new();
    tree.git_dir("repo");
    tree.file(
        "repo/weaft-lint.toml",
        format!(
            "{CODEX}exclude = [\"sub/\"]\n[codex]\nproject_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n"
        ),
    );
    tree.file("repo/sub/TEAM.md", "Too large");
    tree.symlink("alias", "repo");

    let installed = lint(&tree, &["--root", "repo", "--allow-empty", "repo/sub"], 0);
    let aliased = lint(&tree, &["--root", "repo", "--allow-empty", "alias/sub"], 0);

    assert_eq!(aliased, installed);
    assert!(paths(&aliased).is_empty());
    assert!(findings(&aliased, CHAIN).is_empty());
}

#[cfg(unix)]
#[test]
fn review_repair_aliased_directory_and_explicit_file_share_inventory_entry() {
    let tree = Project::new();
    tree.git_dir("repo");
    tree.file(
        "repo/weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n"),
    );
    tree.file("repo/sub/TEAM.md", "keep");
    tree.symlink("alias", "repo");

    let aliased = lint(
        &tree,
        &["--root", "repo", "alias/sub", "repo/sub/TEAM.md"],
        0,
    );

    assert_eq!(paths(&aliased), ["sub/TEAM.md"]);

    let alias_only = lint(&tree, &["--root", "repo", "alias/sub"], 0);
    assert_eq!(paths(&alias_only), ["sub/TEAM.md"]);
}

#[test]
fn review_repair_explicit_config_anchors_overflow_from_unrequested_fallback() {
    let tree = codex_repo();
    let config = "sub/.codex/config.toml";
    tree.file(
        config,
        "project_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    tree.file("sub/TEAM.md", "Too large");

    let scan = lint(&tree, &[config], 1);

    assert_eq!(paths(&scan), [config]);
    let error = finding(&scan, CHAIN, config, "error");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("truncated `sub/TEAM.md`")
    );
}

#[test]
fn review_repair_shadowed_file_does_not_reanchor_overflow() {
    let tree = codex_repo();
    tree.file("sub/.codex/config.toml", "project_doc_max_bytes = 4\n");
    tree.file("sub/AGENTS.md", "keep");
    tree.file("sub/AGENTS.override.md", "Too large");

    let scan = lint(&tree, &["sub/AGENTS.md"], 0);

    assert_eq!(paths(&scan), ["sub/AGENTS.md"]);
    assert!(findings(&scan, CHAIN).is_empty());
    let walked = lint(&tree, &["sub"], 1);
    finding(&walked, CHAIN, "sub/AGENTS.override.md", "error");

    for policy in [
        "exclude = [\"sub/AGENTS.override.md\"]",
        "[ignore]\n\"sub/AGENTS.override.md\" = [\"WLB004\"]",
    ] {
        tree.file("weaft-lint.toml", format!("{CODEX}{policy}\n"));
        for args in [&["sub"][..], &["sub/AGENTS.md"], &["sub", "sub/AGENTS.md"]] {
            let scan = lint(&tree, args, 0);
            assert!(paths(&scan).contains(&"sub/AGENTS.md"));
            assert!(findings(&scan, CHAIN).is_empty());
        }
    }
}

#[test]
fn review_repair_excluded_local_file_only_reports_overflow_in_descendant_chain() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}exclude = [\"sub/AGENTS.md\"]\n"),
    );
    tree.file("AGENTS.md", "ok");
    tree.file("sub/AGENTS.md", "Too large");
    tree.file("sub/.codex/config.toml", "project_doc_max_bytes = 4\n");

    let local = lint(&tree, &[], 0);
    assert_eq!(paths(&local), ["AGENTS.md"]);
    assert!(findings(&local, CHAIN).is_empty());

    tree.file("sub/child/AGENTS.md", "child");
    let descendant = lint(&tree, &[], 1);
    assert_eq!(paths(&descendant), ["AGENTS.md", "sub/child/AGENTS.md"]);
    let error = finding(&descendant, CHAIN, "sub/child/AGENTS.md", "error");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("truncated `sub/AGENTS.md`"));
    assert!(message.contains("skipped `sub/child/AGENTS.md`"));
}

#[test]
fn review_repair_zero_cap_skips_fallback_inventory_and_reports_invalid_sibling_key() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n"),
    );
    tree.file(
        ".codex/config.toml",
        "project_doc_max_bytes = 0\nproject_doc_fallback_filenames = \"invalid\"\n",
    );
    tree.file("TEAM.md", "Too large");

    let scan = lint(&tree, &["--allow-empty"], 0);

    let warning = finding(&scan, INVALID_CONFIG, ".codex/config.toml", "warning");
    assert!(
        warning["message"]
            .as_str()
            .unwrap()
            .contains("project_doc_fallback_filenames")
    );
    assert!(paths(&scan).is_empty());
    assert!(findings(&scan, CHAIN).is_empty());

    tree.file(
        "sub/weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n"),
    );
    tree.file("sub/TEAM.md", "Too large");
    let inherited = lint(&tree, &["--root", "sub", "--allow-empty"], 0);
    finding(
        &inherited,
        INVALID_CONFIG,
        "../.codex/config.toml",
        "warning",
    );
    assert!(paths(&inherited).is_empty());
    assert!(findings(&inherited, CHAIN).is_empty());
}
