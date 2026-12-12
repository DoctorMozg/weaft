//! Codex instruction selection, byte charging and configuration through the CLI.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::Tree;
use predicates::prelude::*;
use serde_json::Value;
use std::fs;
use std::io::ErrorKind;

const CODEX: &str = "version = 1\nhosts = [\"codex\"]\n";
const CHAIN: &str = "WLB004";
const INVALID_CONFIG: &str = "WLS005";
const KIB: usize = 1024;

/// Supply only the selected host; repo and linter layers are set by each test.
fn codex_repo() -> Tree {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("weaft-lint.toml", CODEX);
    tree
}

/// Keep the markerless case independent of a TMPDIR inside a checkout.
fn markerless_tree() -> Tree {
    let bases = [
        std::env::temp_dir(),
        #[cfg(unix)]
        std::path::PathBuf::from("/tmp"),
    ];

    bases
        .iter()
        .find_map(|base| {
            let base = base.canonicalize().ok()?;
            let markerless = base.ancestors().all(|ancestor| {
                fs::symlink_metadata(ancestor.join(".git"))
                    .is_err_and(|error| error.kind() == ErrorKind::NotFound)
            });
            if markerless {
                Tree::new_in(&base).ok()
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("no writable fixture base without a .git ancestor: {bases:?}"))
}

/// Assert the exit code and read the published JSON document.
fn lint(tree: &Tree, args: &[&str], code: i32) -> Value {
    let output = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .code(code);
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

/// Read the findings for one rule without depending on incidental rules.
fn findings<'a>(scan: &'a Value, rule: &str) -> Vec<&'a Value> {
    scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["rule"] == rule)
        .collect()
}

/// Require one finding and verify its published path, severity and host.
fn finding<'a>(scan: &'a Value, rule: &str, path: &str, severity: &str) -> &'a Value {
    let matches = findings(scan, rule);
    let [finding] = matches.as_slice() else {
        panic!("expected one {rule} finding, got {scan}");
    };
    assert_eq!(finding["path"], path);
    assert_eq!(finding["severity"], severity);
    assert_eq!(finding["host"], "codex");
    finding
}

/// Preserve inventory order and duplicates so the assertions can detect either regression.
fn paths(scan: &Value) -> Vec<&str> {
    scan["files_checked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect()
}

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
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.override.md", "a".repeat(40 * KIB));
    let scan = lint(&tree, &[], 1);
    finding(&scan, CHAIN, "AGENTS.override.md", "error");
}

#[test]
fn standard_agents_file_does_not_infer_codex() {
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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

#[test]
fn review_repair_targeted_config_only_directory_returns_normal_overflow_json() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "Too large");
    tree.file("sub/.codex/config.toml", "project_doc_max_bytes = 4\n");

    let scan = lint(&tree, &["sub"], 1);

    let error = finding(&scan, CHAIN, "sub/.codex/config.toml", "error");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("truncated `AGENTS.md`")
    );
    assert!(scan["files_checked"].is_array());
    assert!(scan.get("error").is_none());

    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[ignore]\n\"sub/.codex/config.toml\" = [\"WLB004\"]\n"),
    );
    let suppressed = lint(&tree, &["sub"], 0);
    assert!(findings(&suppressed, CHAIN).is_empty());
}

#[test]
fn review_repair_strict_does_not_escalate_pre_fatal_empty_scan_notices() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 0\n"),
    );
    tree.file(".codex/config.toml", "project_doc_max_bytes = [\n");

    tree.cmd()
        .arg("--strict")
        .assert()
        .code(2)
        .stdout(predicate::str::contains(
            "warning[WLS005 codex-config-invalid]",
        ))
        .stderr(predicate::str::contains("no files found"));

    let fatal = lint(&tree, &["--strict"], 2);
    assert!(fatal.get("error").is_some());
    assert!(fatal.get("findings").is_none());

    let allowed = lint(&tree, &["--strict", "--allow-empty"], 1);
    finding(&allowed, INVALID_CONFIG, ".codex/config.toml", "error");
    assert!(paths(&allowed).is_empty());
}

#[test]
fn review_repair_regular_dot_codex_does_not_create_a_config_endpoint() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4\n"),
    );
    tree.file("AGENTS.md", "Too large");
    tree.file("sub/.codex", "A regular file");

    let scan = lint(&tree, &[], 1);
    assert!(findings(&scan, INVALID_CONFIG).is_empty());
    finding(&scan, CHAIN, "AGENTS.md", "error");
}

#[cfg(unix)]
#[test]
fn review_repair_config_metadata_failure_warns_without_adding_an_overflow_anchor() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4\n"),
    );
    tree.file("AGENTS.md", "Too large");

    let missing = lint(&tree, &[], 1);
    assert!(findings(&missing, INVALID_CONFIG).is_empty());
    finding(&missing, CHAIN, "AGENTS.md", "error");

    let config = "sub/.codex/config.toml";
    tree.symlink(config, config);
    let metadata_error = fs::metadata(tree.path().join(config)).unwrap_err();
    let unreadable = lint(&tree, &[], 1);

    let warning = finding(&unreadable, INVALID_CONFIG, config, "warning");
    assert!(
        warning["message"]
            .as_str()
            .unwrap()
            .contains(&metadata_error.to_string())
    );
    finding(&unreadable, CHAIN, "AGENTS.md", "error");
}

#[cfg(target_os = "linux")]
#[test]
fn review_repair_config_read_failure_warns_and_uses_next_layer() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4\n"),
    );
    tree.file("AGENTS.md", "Too large");
    // Linux exposes this as a regular file, but reading it at offset zero fails.
    tree.symlink(".codex/config.toml", "/proc/self/mem");
    let config = tree.path().join(".codex/config.toml");
    assert!(fs::metadata(&config).unwrap().is_file());
    let read_error = fs::read(&config).unwrap_err();

    let scan = lint(&tree, &[], 1);

    let warning = finding(&scan, INVALID_CONFIG, ".codex/config.toml", "warning");
    assert!(
        warning["message"]
            .as_str()
            .unwrap()
            .contains(&read_error.to_string())
    );
    finding(&scan, CHAIN, "AGENTS.md", "error");
}
