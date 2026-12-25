use super::*;

#[test]
fn chain_overflow_disappears_when_override_replaces_a_child() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "r".repeat(20 * KIB));
    tree.file("sub/AGENTS.md", "c".repeat(20 * KIB));

    let scan = lint(&tree, &[], 1);
    let error = finding(&scan, CHAIN, "sub/AGENTS.md", "error");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("40960") && message.contains("32768"),
        "{message}"
    );
    assert!(message.contains("sub/AGENTS.md"), "{message}");
    let help = error["help"].as_str().unwrap();
    for detail in [
        "trusted",
        "project_root_markers",
        ".git",
        "global",
        "weaft build",
    ] {
        assert!(help.contains(detail), "{help}");
    }

    tree.file("sub/AGENTS.override.md", "Short instructions.");
    assert!(findings(&lint(&tree, &[], 0), CHAIN).is_empty());
}

#[test]
fn empty_override_shadows_oversized_standard_file() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "a".repeat(40 * KIB));
    assert_eq!(findings(&lint(&tree, &[], 1), CHAIN).len(), 1);

    tree.file("AGENTS.override.md", "");
    assert!(findings(&lint(&tree, &[], 0), CHAIN).is_empty());
}

#[test]
fn override_alone_infers_codex() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("AGENTS.override.md", "a".repeat(40 * KIB));
    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "AGENTS.override.md", "error");
}

#[test]
fn standard_agents_file_does_not_infer_codex() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(".claude/rules/style.md", "Use the project style.");
    tree.file("AGENTS.md", "a".repeat(40 * KIB));
    assert!(findings(&lint(&tree, &[], 0), CHAIN).is_empty());

    tree.file("weaft-lint.toml", CODEX);
    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "AGENTS.md", "error");
}

#[test]
fn nearest_git_directory_or_worktree_marker_bounds_an_explicit_chain() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "r".repeat(20 * KIB));
    for child in ["checkout", "worktree"] {
        tree.file(&format!("{child}/AGENTS.md"), "c".repeat(20 * KIB));
    }
    tree.file("unmarked/AGENTS.md", "c".repeat(20 * KIB));
    tree.git_dir("checkout");
    tree.git_file("worktree");

    let scan = lint(
        &tree,
        &[
            "checkout/AGENTS.md",
            "worktree/AGENTS.md",
            "unmarked/AGENTS.md",
        ],
        1,
    );
    finding(&scan, CHAIN, "unmarked/AGENTS.md", "error");
    assert_eq!(
        paths(&scan),
        [
            "checkout/AGENTS.md",
            "unmarked/AGENTS.md",
            "worktree/AGENTS.md"
        ]
    );
}

#[test]
fn without_git_a_directory_has_no_parent_chain() {
    let tree = markerless_tree();
    tree.file("weaft-lint.toml", CODEX);
    tree.file("AGENTS.md", "r".repeat(20 * KIB));
    tree.file("sub/AGENTS.md", "c".repeat(20 * KIB));
    tree.file("overflow/AGENTS.md", "c".repeat(33 * KIB));

    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "overflow/AGENTS.md", "error");
}

#[test]
fn chain_can_include_files_above_the_lint_root() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "r".repeat(40 * KIB));
    tree.file("sub/AGENTS.md", "Child instructions.");
    tree.file("sub/weaft-lint.toml", CODEX);

    let scan = lint(&tree, &["--root", "sub"], 1);
    let error = finding(&scan, CHAIN, "AGENTS.md", "error");
    assert!(error["message"].as_str().unwrap().contains("../AGENTS.md"));
    assert_eq!(paths(&scan), ["AGENTS.md"]);
}

#[test]
fn siblings_do_not_share_a_budget() {
    let tree = codex_repo();
    tree.file("a/AGENTS.md", "a".repeat(20 * KIB));
    tree.file("b/AGENTS.md", "b".repeat(20 * KIB));
    assert!(findings(&lint(&tree, &[], 0), CHAIN).is_empty());
}

#[test]
fn whitespace_only_root_file_does_not_spend_budget() {
    let tree = codex_repo();
    tree.file("AGENTS.md", " \n\t ".repeat(5 * KIB));
    tree.file("sub/AGENTS.md", "a".repeat(20 * KIB));
    assert!(findings(&lint(&tree, &[], 0), CHAIN).is_empty());
}

#[test]
fn whitespace_prefix_after_truncation_leaves_budget_for_the_next_file() {
    let tree = codex_repo();
    tree.file(".codex/config.toml", "project_doc_max_bytes = 8\n");
    tree.file("AGENTS.md", "root");
    tree.file("sub/AGENTS.md", "    X");
    tree.file("sub/leaf/AGENTS.md", "keep");

    let scan = lint(&tree, &[], 1);
    let chain = findings(&scan, CHAIN);
    assert_eq!(chain.len(), 2, "{scan}");
    assert_eq!(chain[0]["path"], "sub/AGENTS.md");
    assert_eq!(chain[1]["path"], "sub/leaf/AGENTS.md");
    let message = chain[1]["message"].as_str().unwrap();
    assert!(message.contains("sub/AGENTS.md"), "{message}");
    assert!(!message.contains("sub/leaf/AGENTS.md"), "{message}");
}

#[test]
fn exactly_at_cap_is_clean_until_a_later_file_is_skipped() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "r".repeat(16 * KIB));
    tree.file("sub/AGENTS.md", "c".repeat(16 * KIB));
    assert!(findings(&lint(&tree, &[], 0), CHAIN).is_empty());

    tree.file("sub/deeper/AGENTS.md", "Lost instructions.");
    let scan = lint(&tree, &[], 1);
    let error = finding(&scan, CHAIN, "sub/deeper/AGENTS.md", "error");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("sub/deeper/AGENTS.md")
    );
}

#[test]
fn excluded_override_still_shadows_an_oversized_standard_file() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "r".repeat(40 * KIB));
    tree.file("sub/AGENTS.md", "Child instructions.");
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}exclude = [\"AGENTS.override.md\"]\n"),
    );

    let scan = lint(&tree, &[], 1);
    let error_paths: Vec<_> = findings(&scan, CHAIN)
        .iter()
        .map(|error| error["path"].as_str().unwrap())
        .collect();
    assert_eq!(error_paths, ["AGENTS.md", "sub/AGENTS.md"]);

    tree.file("AGENTS.override.md", "Short override.");
    let scan = lint(&tree, &[], 0);
    assert!(findings(&scan, CHAIN).is_empty());
    assert_eq!(paths(&scan), ["AGENTS.md", "sub/AGENTS.md"]);
}

#[test]
fn repo_cap_takes_precedence_over_linter_cap_and_defaults() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "a".repeat(5 * KIB));
    assert!(findings(&lint(&tree, &[], 0), CHAIN).is_empty());

    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4096\n"),
    );
    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "AGENTS.md", "error");

    tree.file(".codex/config.toml", "project_doc_max_bytes = 8192\n");
    assert!(findings(&lint(&tree, &[], 0), CHAIN).is_empty());

    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 8192\n"),
    );
    tree.file(".codex/config.toml", "project_doc_max_bytes = 4096\n");
    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "AGENTS.md", "error");

    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 1024\n"),
    );
    tree.file("AGENTS.md", "a".repeat(40 * KIB));
    tree.file(".codex/config.toml", "project_doc_max_bytes = 0\n");
    let scan = lint(&tree, &[], 0);
    assert!(findings(&scan, CHAIN).is_empty());
    assert!(findings(&scan, INVALID_CONFIG).is_empty());
}

#[test]
fn closest_repo_cap_only_applies_to_its_subtree() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "r".repeat(2 * KIB));
    tree.file(".codex/config.toml", "project_doc_max_bytes = 4096\n");
    tree.file("wide/.codex/config.toml", "project_doc_max_bytes = 8192\n");
    tree.file("wide/AGENTS.md", "w".repeat(3 * KIB));
    tree.file("narrow/AGENTS.md", "n".repeat(3 * KIB));

    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "narrow/AGENTS.md", "error");
}

#[test]
fn config_only_child_is_checked_against_inherited_instructions() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "r".repeat(5 * KIB));
    tree.file("sub/.codex/config.toml", "project_doc_max_bytes = 4096\n");

    let scan = lint(&tree, &[], 1);
    let error = finding(&scan, CHAIN, "sub/.codex/config.toml", "error");
    assert!(error["message"].as_str().unwrap().contains("AGENTS.md"));
}

#[test]
fn fallback_only_tree_counts_one_trimmed_fallback_in_config_order() {
    let tree = codex_repo();
    tree.file(
        ".codex/config.toml",
        "project_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\" TEAM.md \", \"SECOND.md\"]\n",
    );
    tree.file("TEAM.md", "keep");
    tree.file("SECOND.md", "Too large");

    let scan = lint(&tree, &[], 0);
    assert!(findings(&scan, CHAIN).is_empty());
    assert_eq!(paths(&scan), ["TEAM.md"]);

    tree.file("TEAM.md", "Too large");
    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "TEAM.md", "error");
    assert_eq!(paths(&scan), ["TEAM.md"]);
}

#[test]
fn standard_instructions_outrank_a_fallback_that_would_fit() {
    let tree = codex_repo();
    tree.file(
        ".codex/config.toml",
        "project_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    tree.file("AGENTS.md", "Too large");
    tree.file("TEAM.md", "keep");

    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "AGENTS.md", "error");
    assert_eq!(paths(&scan), ["AGENTS.md"]);
}

#[test]
fn linter_fallback_list_applies_until_the_repo_replaces_it() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n"),
    );
    tree.file("TEAM.md", "keep");
    tree.file("OTHER.md", "Too large");

    let scan = lint(&tree, &[], 0);
    assert!(findings(&scan, CHAIN).is_empty());
    assert_eq!(paths(&scan), ["TEAM.md"]);

    tree.file(
        ".codex/config.toml",
        "project_doc_fallback_filenames = [\"OTHER.md\"]\n",
    );
    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "OTHER.md", "error");
    assert_eq!(paths(&scan), ["OTHER.md"]);
}

#[test]
fn explicit_directory_finds_fallback_and_explicit_file_is_counted_once() {
    let tree = codex_repo();
    tree.file(
        ".codex/config.toml",
        "project_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    tree.file("a/TEAM.md", "Too large");
    tree.file("b/TEAM.md", "Outside the scan");
    tree.file("z/AGENTS.md", "keep");

    let scan = lint(&tree, &["a"], 1);
    finding(&scan, CHAIN, "a/TEAM.md", "error");
    assert_eq!(paths(&scan), ["a/TEAM.md"]);

    let scan = lint(&tree, &["z/AGENTS.md", "a", "a/TEAM.md"], 1);
    finding(&scan, CHAIN, "a/TEAM.md", "error");
    assert_eq!(paths(&scan), ["a/TEAM.md", "z/AGENTS.md"]);
}

#[test]
fn explicitly_named_instructions_under_exclude_report_overflow() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!(
            "{CODEX}exclude = [\"legacy/\"]\n[codex]\nproject_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n"
        ),
    );
    let standard = "legacy/standard/AGENTS.md";
    let fallback = "legacy/fallback/TEAM.md";
    tree.file(standard, "Too large");
    tree.file(fallback, "Too large");

    let walked = lint(&tree, &["--allow-empty"], 0);
    assert!(findings(&walked, CHAIN).is_empty());
    assert!(paths(&walked).is_empty());

    let explicit = lint(&tree, &[standard, fallback], 1);
    assert_eq!(paths(&explicit), [fallback, standard]);
    assert_eq!(
        findings(&explicit, CHAIN)
            .iter()
            .map(|finding| {
                (
                    finding["path"].as_str().unwrap(),
                    finding["severity"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>(),
        [(fallback, "error"), (standard, "error")]
    );
}

#[test]
fn explicitly_named_config_under_exclude_reports_invalid_values() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}exclude = [\"legacy/\"]\n"),
    );
    let config = "legacy/.codex/config.toml";
    tree.file(config, "project_doc_max_bytes = -1\n");

    let walked = lint(&tree, &["--allow-empty"], 0);
    assert!(findings(&walked, INVALID_CONFIG).is_empty());
    assert!(paths(&walked).is_empty());

    let explicit = lint(&tree, &[config], 0);
    finding(&explicit, INVALID_CONFIG, config, "warning");
    assert_eq!(paths(&explicit), [config]);
}

#[test]
fn excluded_fallback_still_spends_budget_and_stays_out_of_inventory() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}exclude = [\"TEAM.md\"]\n"),
    );
    tree.file(
        ".codex/config.toml",
        "project_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    tree.file("TEAM.md", "root");
    tree.file("sub/AGENTS.md", "more");

    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "sub/AGENTS.md", "error");
    assert_eq!(paths(&scan), ["sub/AGENTS.md"]);
}

#[test]
fn fallback_rejects_invalid_names_and_skips_directories() {
    let tree = codex_repo();
    tree.file(
        "nested/.codex/config.toml",
        r#"
project_doc_max_bytes = 4
project_doc_fallback_filenames = [" ", ".", "..", "a/b", "zero\u0000byte", "directory", "TEAM.md"]
"#,
    );
    tree.dir("nested/directory");
    tree.file("nested/a/b", "Too large");
    tree.file("nested/TEAM.md", "keep");

    let scan = lint(&tree, &[], 0);
    assert!(findings(&scan, CHAIN).is_empty());
    assert_eq!(paths(&scan), ["nested/TEAM.md"]);
}
