//! Codex symlink selection and failure handling through the executable.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::Project;

use serde_json::Value;

use std::fs::{self, Permissions};

use std::io::ErrorKind;

use std::os::unix::fs::PermissionsExt;

use std::path::{Path, PathBuf};

const CODEX: &str = "version = 1\nhosts = [\"codex\"]\n";

const BUDGET: &str = "WLB004";

const UNREADABLE: &str = "WLX005";

/// Make Codex selection explicit so a loop cannot change the inferred hosts.
fn codex_repo(settings: &str) -> Project {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("weaft-lint.toml", format!("{CODEX}{settings}"));
    tree
}

/// Check the actual exit status before interpreting the public JSON payload.
fn lint(tree: &Project, args: &[&str], code: i32) -> Value {
    let output = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .code(code);
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

/// Find all diagnostics for one rule without dropping same-rule duplicates.
fn findings<'a>(scan: &'a Value, rule: &str) -> Vec<&'a Value> {
    scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["rule"] == rule)
        .collect()
}

/// A failed environment returns a single Codex error and no partial budget finding.
fn assert_unreadable(scan: &Value, path: &str) {
    let matches = findings(scan, UNREADABLE);
    let [finding] = matches.as_slice() else {
        panic!("expected one {UNREADABLE} finding, got {scan}");
    };
    assert_eq!(finding["path"], path);
    assert_eq!(finding["severity"], "error");
    assert_eq!(finding["host"], "codex");
    assert!(
        finding["message"]
            .as_str()
            .unwrap()
            .contains("drops every project doc"),
        "{finding}"
    );
    assert!(findings(scan, BUDGET).is_empty(), "{scan}");
}

/// Restore the original mode even if an assertion interrupts a permission fixture.
struct RemovedPermissions {
    path: PathBuf,
    permissions: Permissions,
}

impl Drop for RemovedPermissions {
    fn drop(&mut self) {
        fs::set_permissions(&self.path, self.permissions.clone()).unwrap();
    }
}

/// Keep the original permissions for the target that will be locked down.
fn remove_permissions(path: &Path) -> RemovedPermissions {
    let removed = RemovedPermissions {
        path: path.to_owned(),
        permissions: fs::metadata(path).unwrap().permissions(),
    };
    fs::set_permissions(path, Permissions::from_mode(0o000)).unwrap();
    removed
}

/// Privileged runners may still access a path after chmod.
fn permission_denied<T>(result: std::io::Result<T>) -> bool {
    match result {
        Ok(_) => false,
        Err(error) => {
            assert_eq!(error.kind(), ErrorKind::PermissionDenied);
            true
        },
    }
}

/// Verify the selected path has regular metadata before forcing its read failure.
fn deny_read(path: &Path) -> Option<RemovedPermissions> {
    assert!(fs::metadata(path).unwrap().is_file());
    let permissions = remove_permissions(path);
    permission_denied(fs::read(path)).then_some(permissions)
}

#[test]
fn regular_symlink_charges_the_target_bytes() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 4\n");
    tree.file("linked-target.md", "123456789");
    tree.symlink("AGENTS.md", "linked-target.md");

    let scan = lint(&tree, &[], 1);

    let matches = findings(&scan, BUDGET);
    let [finding] = matches.as_slice() else {
        panic!("expected one budget finding, got {scan}");
    };
    assert_eq!(finding["path"], "AGENTS.md");
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("total 9 bytes"), "{message}");
    assert!(message.contains("truncated `AGENTS.md`"), "{message}");
    assert!(findings(&scan, UNREADABLE).is_empty());
}

#[test]
fn whitespace_symlink_shadows_the_fallback_without_spending_budget() {
    let tree = codex_repo(
        "[codex]\nproject_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    tree.file("linked-target.md", "     ");
    tree.symlink("AGENTS.md", "linked-target.md");
    tree.file("TEAM.md", "Oversized fallback");
    tree.file("sub/AGENTS.md", "YYYY");

    let scan = lint(&tree, &[], 0);

    assert!(findings(&scan, BUDGET).is_empty());
    assert!(findings(&scan, UNREADABLE).is_empty());
}

#[test]
fn truncated_whitespace_prefix_leaves_budget_for_the_descendant() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 4\n");
    tree.file("linked-target.md", "    X");
    tree.symlink("AGENTS.md", "linked-target.md");
    tree.file("sub/AGENTS.md", "Y");

    let scan = lint(&tree, &["sub"], 1);

    let matches = findings(&scan, BUDGET);
    let [finding] = matches.as_slice() else {
        panic!("expected one descendant budget finding, got {scan}");
    };
    assert_eq!(finding["path"], "sub/AGENTS.md");
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("total 6 bytes"), "{message}");
    assert!(
        message.ends_with("Codex truncated `AGENTS.md`."),
        "{message}"
    );
    assert!(findings(&scan, UNREADABLE).is_empty());
}

#[test]
fn dangling_override_leaves_the_standard_instruction_in_force() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 4\n");
    tree.symlink("AGENTS.override.md", "missing.md");
    tree.file("AGENTS.md", "12345");

    let scan = lint(&tree, &[], 1);

    let matches = findings(&scan, BUDGET);
    let [finding] = matches.as_slice() else {
        panic!("expected one budget finding, got {scan}");
    };
    assert_eq!(finding["path"], "AGENTS.md");
    assert!(findings(&scan, UNREADABLE).is_empty());
}

#[test]
fn directory_symlink_leaves_the_fallback_in_force() {
    let tree = codex_repo(
        "[codex]\nproject_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    tree.dir("target");
    tree.symlink("AGENTS.md", "target");
    tree.file("TEAM.md", "12345");

    let scan = lint(&tree, &[], 1);

    let matches = findings(&scan, BUDGET);
    let [finding] = matches.as_slice() else {
        panic!("expected one fallback budget finding, got {scan}");
    };
    assert_eq!(finding["path"], "TEAM.md");
    assert!(findings(&scan, UNREADABLE).is_empty());
}

/// The same nested probe failure is checked under both budget states.
fn assert_nested_loop(root_contents: &str) {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 4\n");
    tree.file("AGENTS.md", root_contents);
    tree.symlink("sub/AGENTS.md", "sub/AGENTS.md");

    let scan = lint(&tree, &[], 1);

    assert_unreadable(&scan, "sub/AGENTS.md");
}

#[test]
fn nested_loop_errors_with_budget_left() {
    assert_nested_loop("abc");
}

#[test]
fn nested_loop_errors_after_the_budget_is_spent() {
    assert_nested_loop("abcd");
}

#[test]
fn valid_override_shadows_a_loop_in_the_same_directory() {
    let tree = codex_repo("");
    tree.symlink("sub/AGENTS.md", "sub/AGENTS.md");
    tree.file("sub/AGENTS.override.md", "");

    let scan = lint(&tree, &[], 0);

    assert!(findings(&scan, UNREADABLE).is_empty());
}

#[test]
fn native_fallback_probe_error_respects_codex_precedence() {
    let fallback_settings = "[codex]\nproject_doc_fallback_filenames = [\"CLAUDE.md\"]\n";
    let tree = codex_repo(fallback_settings);
    tree.symlink("CLAUDE.md", "CLAUDE.md");

    let active = lint(&tree, &[], 1);
    assert_unreadable(&active, "CLAUDE.md");

    tree.file("AGENTS.override.md", "");
    let shadowed = lint(&tree, &[], 0);
    assert!(shadowed["findings"].as_array().unwrap().is_empty());

    tree.file(
        "weaft-lint.toml",
        format!("version = 1\nhosts = [\"codex\", \"claude-code\"]\n{fallback_settings}"),
    );
    let shared = lint(&tree, &[], 2);
    assert!(
        shared["error"]["message"]
            .as_str()
            .unwrap()
            .contains("CLAUDE.md")
    );

    tree.file("weaft-lint.toml", CODEX);
    let unrelated = lint(&tree, &[], 2);
    assert!(
        unrelated["error"]["message"]
            .as_str()
            .unwrap()
            .contains("CLAUDE.md")
    );
}

#[test]
fn native_fallback_probe_error_is_skipped_at_zero_cap() {
    let tree = codex_repo(
        "[codex]\nproject_doc_max_bytes = 0\nproject_doc_fallback_filenames = [\"CLAUDE.md\"]\n",
    );
    tree.file("AGENTS.md", "standard instructions");
    tree.symlink("CLAUDE.md", "CLAUDE.md");

    let scan = lint(&tree, &[], 0);
    assert!(scan["findings"].as_array().unwrap().is_empty());
}

#[test]
fn zero_cap_child_config_skips_ancestor_fallback_probe_errors() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 0\n");
    tree.symlink("CLAUDE.md", "CLAUDE.md");
    tree.file(
        "child/.codex/config.toml",
        "project_doc_fallback_filenames = [\"CLAUDE.md\"]\n",
    );

    let config_only = lint(&tree, &["--allow-empty"], 0);
    assert!(config_only["findings"].as_array().unwrap().is_empty());

    tree.file("child/AGENTS.md", "child instructions");
    let scan = lint(&tree, &[], 0);
    assert!(scan["findings"].as_array().unwrap().is_empty());
}

#[test]
fn zero_cap_child_chain_skips_an_explicit_ancestor_fallback_read_error() {
    let tree = codex_repo("");
    tree.file("TEAM.md", "ancestor instructions");
    tree.file("child/other.md", "ordinary prompt");
    tree.file(
        "child/.codex/config.toml",
        "project_doc_max_bytes = 0\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n",
    );
    let Some(_permissions) = deny_read(&tree.path().join("TEAM.md")) else {
        return;
    };

    let unrelated = lint(&tree, &["TEAM.md", "child/other.md"], 2);
    assert!(
        unrelated["error"]["message"]
            .as_str()
            .unwrap()
            .contains("TEAM.md")
    );

    tree.file("child/AGENTS.md", "child instructions");
    let scan = lint(&tree, &["TEAM.md", "child/AGENTS.md"], 0);
    assert!(scan["findings"].as_array().unwrap().is_empty());
}

#[test]
fn walked_child_uses_an_inherited_zero_cap_without_probing_local_fallbacks() {
    let tree = codex_repo("");
    tree.file("TEAM.md", "ancestor instructions");
    tree.file("parent/child/NOTES.md", "child instructions");
    tree.file("parent/child/other.md", "ordinary prompt");
    tree.file(
        "parent/.codex/config.toml",
        "project_doc_max_bytes = 0\nproject_doc_fallback_filenames = [\"TEAM.md\", \"NOTES.md\"]\n",
    );
    let Some(_permissions) = deny_read(&tree.path().join("TEAM.md")) else {
        return;
    };

    let unrelated = lint(&tree, &["TEAM.md", "parent/child/other.md"], 2);
    assert!(
        unrelated["error"]["message"]
            .as_str()
            .unwrap()
            .contains("TEAM.md")
    );
    let scan = lint(&tree, &["TEAM.md", "parent/child"], 0);
    assert!(scan["findings"].as_array().unwrap().is_empty());
}

#[test]
fn explicit_unreadable_fallback_respects_precedence_and_zero_cap() {
    let settings = "[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n";
    let tree = codex_repo(settings);
    tree.file("linked-target.md", "instructions");
    tree.symlink("TEAM.md", "linked-target.md");
    let Some(_permissions) = deny_read(&tree.path().join("TEAM.md")) else {
        return;
    };

    tree.file("AGENTS.override.md", "");
    let shadowed = lint(&tree, &["TEAM.md"], 0);
    assert!(shadowed["findings"].as_array().unwrap().is_empty());

    fs::remove_file(tree.path().join("AGENTS.override.md")).unwrap();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}{settings}project_doc_max_bytes = 0\n"),
    );
    let disabled = lint(&tree, &["TEAM.md"], 0);
    assert!(disabled["findings"].as_array().unwrap().is_empty());
}

#[test]
fn descendant_fallback_settings_require_an_in_scope_chain() {
    let tree = codex_repo("");
    tree.file("prompt.md", "ordinary prompt");
    tree.file(
        "child/.codex/config.toml",
        "project_doc_fallback_filenames = [\"prompt.md\"]\n",
    );
    tree.file("child/other.md", "another prompt");
    let Some(_permissions) = deny_read(&tree.path().join("prompt.md")) else {
        return;
    };

    let unrelated = lint(&tree, &["prompt.md", "child/other.md"], 2);
    assert!(
        unrelated["error"]["message"]
            .as_str()
            .unwrap()
            .contains("prompt.md")
    );

    tree.file("child/AGENTS.md", "child instructions");
    let inherited = lint(&tree, &["prompt.md", "child/AGENTS.md"], 1);
    assert_unreadable(&inherited, "child/AGENTS.md");
}

#[test]
fn explicitly_named_fallback_surfaces_a_higher_priority_probe_error() {
    let tree = codex_repo("[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n");
    tree.file("TEAM.md", "instructions");
    tree.symlink("AGENTS.override.md", "AGENTS.override.md");

    let readable = lint(&tree, &["TEAM.md"], 1);
    assert_unreadable(&readable, "AGENTS.override.md");

    let Some(_permissions) = deny_read(&tree.path().join("TEAM.md")) else {
        return;
    };
    let unreadable = lint(&tree, &["TEAM.md"], 1);
    assert_unreadable(&unreadable, "AGENTS.override.md");
}

#[test]
fn explicitly_named_fallback_surfaces_a_higher_priority_read_error() {
    let tree = codex_repo("[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n");
    tree.file("TEAM.md", "fallback instructions");
    tree.file("override-target.md", "override instructions");
    tree.symlink("AGENTS.override.md", "override-target.md");
    let Some(_permissions) = deny_read(&tree.path().join("AGENTS.override.md")) else {
        return;
    };

    let scan = lint(&tree, &["TEAM.md"], 1);
    assert_unreadable(&scan, "AGENTS.override.md");
}

#[test]
fn zero_byte_cap_disables_the_chain_before_probing_a_loop() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 0\n");
    tree.file("AGENTS.md", "root instructions");
    tree.symlink("sub/AGENTS.md", "sub/AGENTS.md");

    let scan = lint(&tree, &[], 0);

    assert!(findings(&scan, BUDGET).is_empty());
    assert!(findings(&scan, UNREADABLE).is_empty());
}

#[test]
fn unreadable_regular_target_keeps_a_zero_cap_scan_nonempty() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 0\n");
    tree.file("linked-target.md", "instructions");
    tree.symlink("AGENTS.override.md", "linked-target.md");
    let Some(_permissions) = deny_read(&tree.path().join("AGENTS.override.md")) else {
        return;
    };

    for args in [&[][..], &["AGENTS.override.md"][..]] {
        assert!(
            lint(&tree, args, 0)["findings"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn unreadable_empty_regular_target_keeps_an_exhausted_scan_nonempty() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 4\n");
    tree.file("AGENTS.md", "abcd");
    tree.file("linked-target.md", "");
    tree.symlink("sub/AGENTS.md", "linked-target.md");
    let Some(_permissions) = deny_read(&tree.path().join("sub/AGENTS.md")) else {
        return;
    };

    for args in [["sub"], ["sub/AGENTS.md"]] {
        assert!(
            lint(&tree, &args, 0)["findings"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn a_loop_as_the_only_endpoint_is_an_error_even_without_allow_empty() {
    let tree = Project::new();
    tree.git_file(".");
    tree.file("weaft-lint.toml", CODEX);
    tree.symlink("sub/AGENTS.md", "sub/AGENTS.md");

    let scan = lint(&tree, &[], 1);
    assert_unreadable(&scan, "sub/AGENTS.md");

    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[rules]\nWLX005 = \"off\"\n"),
    );
    let suppressed = lint(&tree, &[], 0);
    assert!(findings(&suppressed, UNREADABLE).is_empty());
}

#[test]
fn unreadable_regular_target_errors_when_reached_and_discards_partial_budget_results() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 4\n");
    tree.file("AGENTS.md", "    X");
    tree.file("linked-target.md", "instructions");
    tree.symlink("sub/AGENTS.md", "linked-target.md");
    let Some(_permissions) = deny_read(&tree.path().join("sub/AGENTS.md")) else {
        return;
    };

    let reached = lint(&tree, &["sub"], 1);
    assert_unreadable(&reached, "sub/AGENTS.md");
}

#[test]
fn unreadable_regular_target_is_skipped_after_budget_exhaustion() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 4\n");
    tree.file("AGENTS.md", "abcd");
    tree.file("linked-target.md", "instructions");
    tree.symlink("sub/AGENTS.md", "linked-target.md");
    let Some(_permissions) = deny_read(&tree.path().join("sub/AGENTS.md")) else {
        return;
    };

    let exhausted = lint(&tree, &[], 1);

    assert!(findings(&exhausted, UNREADABLE).is_empty());
    let matches = findings(&exhausted, BUDGET);
    let [finding] = matches.as_slice() else {
        panic!("expected one budget finding, got {exhausted}");
    };
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("skipped `sub/AGENTS.md`"), "{message}");
}

#[test]
fn unsearchable_link_target_fails_during_probing_even_after_budget_exhaustion() {
    let tree = codex_repo("[codex]\nproject_doc_max_bytes = 4\n");
    tree.file("AGENTS.md", "abcd");
    let targets = Project::new();
    targets.file("private/doc.md", "instructions");
    tree.symlink("sub/AGENTS.md", targets.path().join("private/doc.md"));
    let _permissions = remove_permissions(&targets.path().join("private"));
    if !permission_denied(fs::metadata(tree.path().join("sub/AGENTS.md"))) {
        return;
    }

    let scan = lint(&tree, &[], 1);

    assert_unreadable(&scan, "sub/AGENTS.md");
}

#[test]
fn a_probe_failure_takes_precedence_over_an_earlier_read_failure() {
    let tree = codex_repo("");
    tree.file("linked-target.md", "root instructions");
    tree.symlink("AGENTS.md", "linked-target.md");
    tree.symlink("sub/AGENTS.md", "sub/AGENTS.md");
    let Some(_permissions) = deny_read(&tree.path().join("AGENTS.md")) else {
        return;
    };

    let scan = lint(&tree, &["sub"], 1);

    assert_unreadable(&scan, "sub/AGENTS.md");
}

#[test]
fn explicit_unreadable_fallback_uses_codex_handling() {
    let tree = codex_repo("[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n");
    tree.file("linked-target.md", "instructions");
    tree.symlink("TEAM.md", "linked-target.md");
    let Some(_permissions) = deny_read(&tree.path().join("TEAM.md")) else {
        return;
    };

    let fallback = lint(&tree, &["TEAM.md"], 1);
    assert_unreadable(&fallback, "TEAM.md");
}

#[test]
fn explicit_unreadable_prompt_keeps_its_read_error() {
    let tree = codex_repo("[codex]\nproject_doc_fallback_filenames = [\"TEAM.md\"]\n");
    tree.file("linked-target.md", "instructions");
    tree.symlink("prompt.md", "linked-target.md");
    let Some(_permissions) = deny_read(&tree.path().join("prompt.md")) else {
        return;
    };

    let prompt = lint(&tree, &["prompt.md"], 2);
    let error = prompt["error"]["message"].as_str().unwrap();
    assert!(error.contains("cannot read file"), "{error}");
    assert!(error.contains("prompt.md"), "{error}");
}

#[test]
fn explicitly_named_loop_is_still_an_invalid_input() {
    let tree = codex_repo("");
    tree.symlink("AGENTS.md", "AGENTS.md");

    let scan = lint(&tree, &["--allow-empty", "AGENTS.md"], 2);
    let error = scan["error"]["message"].as_str().unwrap();
    assert!(error.contains("cannot inspect input"), "{error}");
    assert!(error.contains("AGENTS.md"), "{error}");
}

#[test]
fn selected_agents_md_reader_keeps_its_shared_instruction_error() {
    let tree = codex_repo("");
    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = [\"codex\", \"agents-md\"]\n",
    );
    tree.symlink("AGENTS.md", "AGENTS.md");
    tree.file("AGENTS.override.md", "valid Codex override");

    let scan = lint(&tree, &[], 2);
    let error = scan["error"]["message"].as_str().unwrap();
    assert!(error.contains("cannot inspect file link"), "{error}");
    assert!(error.contains("AGENTS.md"), "{error}");
}

#[test]
fn selected_agents_md_reader_still_checks_a_readable_shared_instruction() {
    let tree = codex_repo("");
    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = [\"codex\", \"agents-md\"]\n",
    );
    tree.file("linked-target.md", "---\nname: @invalid\n---\nMarkdown");
    tree.symlink("AGENTS.md", "linked-target.md");
    tree.file("AGENTS.override.md", "valid Codex override");

    let scan = lint(&tree, &[], 0);

    let matches = findings(&scan, "WLS004");
    let [finding] = matches.as_slice() else {
        panic!("expected one YAML finding, got {scan}");
    };
    assert_eq!(finding["path"], "AGENTS.md");
    assert_eq!(finding["host"], "agents-md");
    assert!(findings(&scan, UNREADABLE).is_empty());
}
