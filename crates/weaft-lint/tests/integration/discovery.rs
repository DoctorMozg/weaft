//! CLI checks for repository discovery and explicit inputs.

use crate::support::Project;

use predicates::prelude::*;

/// The error for a file that is not UTF-8. The directory in front is spelled per platform.
fn unreadable_text(file: &str) -> impl Predicate<str> {
    predicate::str::starts_with("weaft-lint: cannot read file ").and(predicate::str::ends_with(
        format!("{file}: stream did not contain valid UTF-8\n"),
    ))
}

#[test]
fn empty_scan_requires_allow_empty() {
    let tree = Project::new();
    tree.git_dir(".");

    tree.cmd()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no files found under "));

    tree.cmd()
        .arg("--allow-empty")
        .assert()
        .success()
        .stdout("0 files checked, no issues\n");
}

#[test]
fn git_file_marks_the_root_when_called_from_a_subdirectory() {
    let tree = Project::new();
    tree.git_file(".");
    tree.file("AGENTS.md", "# Instructions\n");
    tree.dir("pkg/src");

    tree.cmd()
        .current_dir(tree.path().join("pkg/src"))
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[test]
fn worktree_under_claude_keeps_exclusions_outside_its_own_host_dirs() {
    let tree = Project::new();
    let checkout = ".claude/worktrees/feature";
    tree.git_file(checkout);
    tree.file(
        &format!("{checkout}/AGENTS.md"),
        "# Worktree instructions\n",
    );
    tree.file(
        &format!("{checkout}/.claude/skills/dist/SKILL.md"),
        "# Worktree skill\n",
    );
    for excluded in ["dist", "node_modules", "target", "vendor", ".venv"] {
        tree.file(&format!("{checkout}/{excluded}/AGENTS.md"), [0xff]);
    }

    tree.cmd()
        .current_dir(tree.path().join(checkout))
        .assert()
        .success()
        .stdout("2 files checked, no issues\n");
}

#[test]
fn explicit_nested_checkout_from_its_parent_keeps_its_own_walk_boundary() {
    let tree = Project::new();
    tree.file("AGENTS.md", "# Parent instructions\n");
    tree.git_dir("checkout");
    tree.file("checkout/AGENTS.md", "# Selected instructions\n");
    tree.file("checkout/dist/AGENTS.md", [0xff]);
    tree.git_file("checkout/nested");
    tree.file("checkout/nested/AGENTS.md", [0xff]);

    for parent_is_checkout in [false, true] {
        if parent_is_checkout {
            tree.git_dir(".");
        }
        tree.cmd()
            .arg("checkout")
            .assert()
            .success()
            .stdout("1 file checked, no issues\n");
    }
}

#[test]
fn explicit_external_directories_walk_from_the_named_path() {
    let tree = Project::new();
    tree.git_dir("caller");
    tree.git_file("vendor/checkout");
    tree.file("vendor/checkout/AGENTS.md", "# Selected instructions\n");
    tree.file("vendor/checkout/node_modules/AGENTS.md", [0xff]);
    tree.file("vendor/pkg/AGENTS.md", "# External instructions\n");

    for path in [
        tree.path().join("vendor/checkout"),
        "../vendor/checkout".into(),
        "../vendor/pkg".into(),
    ] {
        tree.cmd()
            .current_dir(tree.path().join("caller"))
            .arg(path)
            .assert()
            .success()
            .stdout("1 file checked, no issues\n");
    }
}

#[test]
fn explicit_external_host_directories_keep_host_exemptions() {
    let tree = Project::new();
    tree.git_dir("caller");
    tree.file("other/.claude/skills/dist/SKILL.md", "# Skill\n");

    for repository in [false, true] {
        if repository {
            tree.git_dir("other");
        }
        for path in [
            "../other/.claude",
            "../other/.claude/skills",
            "../other/.claude/skills/dist",
        ] {
            tree.cmd()
                .current_dir(tree.path().join("caller"))
                .arg(path)
                .assert()
                .success()
                .stdout("1 file checked, no issues\n");
        }
    }
}

#[test]
fn explicit_markerless_tree_ignores_unrelated_host_ancestors() {
    let tree = Project::new();
    tree.git_dir("caller");
    tree.file(
        "other/.claude/worktrees/scratch/AGENTS.md",
        "# Scratch instructions\n",
    );
    tree.file("other/.claude/worktrees/scratch/dist/AGENTS.md", [0xff]);

    tree.cmd()
        .current_dir(tree.path().join("caller"))
        .arg("../other/.claude/worktrees/scratch")
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[test]
fn explicitly_named_subdirectory_of_nested_checkout_is_walked() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.git_file("checkout");
    tree.file("checkout/sub/AGENTS.md", "# Instructions\n");
    tree.git_dir("checkout/sub/nested");
    tree.file("checkout/sub/nested/AGENTS.md", [0xff]);

    tree.cmd()
        .arg("--allow-empty")
        .assert()
        .success()
        .stdout("0 files checked, no issues\n");
    tree.cmd()
        .arg("checkout/sub")
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[test]
fn external_checkout_paths_respect_ancestor_exclusions() {
    let tree = Project::new();
    tree.git_dir("caller");
    tree.git_dir("other");
    tree.file("other/dist/pkg/AGENTS.md", "# Excluded\n");
    tree.file("other/.git/AGENTS.md", "# Git metadata\n");
    tree.file("other/dist/.claude/skills/example/SKILL.md", "# Excluded\n");

    for path in [
        "../other/dist/pkg",
        "../other/.git",
        "../other/dist/.claude",
    ] {
        tree.cmd()
            .current_dir(tree.path().join("caller"))
            .args(["--allow-empty", path])
            .assert()
            .success()
            .stdout("0 files checked, no issues\n");
    }
}

#[test]
fn root_override_limits_the_cli_scan() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "# Outside selected root\n");
    tree.file("pkg/AGENTS.md", "# Inside selected root\n");

    tree.cmd()
        .assert()
        .success()
        .stdout("2 files checked, no issues\n");
    tree.cmd()
        .args(["--root", "pkg"])
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[test]
fn explicit_file_and_directory_work_with_strict() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "# Unrequested instructions\n");
    tree.file("CLAUDE.md", "# Unrequested Claude memory\n");
    tree.file("prompts/x.md", "# Explicit prompt\n");
    tree.file("pkg/.cursor/rules/a.mdc", "# Rule\n");

    tree.cmd()
        .assert()
        .success()
        .stdout("3 files checked, no issues\n");
    tree.cmd()
        .args(["--strict", "prompts/x.md", "pkg"])
        .assert()
        .success()
        .stdout("2 files checked, no issues\n");
}

#[test]
fn antigravity_probes_both_manifests_above_selected_agent_inputs() {
    use serde_json::{Value, json};

    let agent = "plugins/review/agents/review/agent.md";
    for (manifest, data) in [
        (".antigravity-plugin/plugin.json", r#"{"name":"review"}"#),
        (
            "plugin.json",
            include_str!("../fixtures/antigravity_packages/manifest.json"),
        ),
    ] {
        let tree = Project::new();
        tree.git_dir(".");
        tree.file(&format!("plugins/review/{manifest}"), data);
        tree.file(agent, "---\nname: review\n---\nReview the files.\n");
        tree.file("plugins/review/agents/unselected.md", "# Other agent\n");

        for (input, kind) in [
            ("plugins/review/agents/review", "antigravity-agent"),
            (agent, "prompt"),
        ] {
            let result = tree
                .cmd()
                .args(["--format", "json", "--allow-empty", input])
                .assert()
                .success();
            let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
            assert_eq!(
                report["files_checked"],
                json!([{"path": agent, "kind": kind}]),
                "{manifest}, {input}: {report}"
            );
            let findings = report["findings"].as_array().unwrap();
            assert_eq!(findings.len(), 1, "{manifest}, {input}: {report}");
            assert_eq!(findings[0]["path"], agent, "{report}");
            assert_eq!(findings[0]["host"], "antigravity", "{report}");
            assert_eq!(findings[0]["rule"], "WLS011", "{report}");
            assert!(
                findings[0]["message"]
                    .as_str()
                    .unwrap()
                    .contains("description"),
                "{report}"
            );
        }
    }
}

#[test]
fn selecting_an_outer_manifest_leaves_nested_checkout_findings_unchanged() {
    use serde_json::{Value, json};

    let tree = Project::new();
    tree.git_dir(".");
    tree.git_dir("agents/review");
    let manifest = ".antigravity-plugin/plugin.json";
    let agent = "agents/review/agent.md";
    tree.file(manifest, r#"{"name":"outer"}"#);
    tree.file(
        agent,
        "---\nname: review\nmodel: false\n---\nReview the files.\n",
    );

    for inputs in [vec![agent], vec![manifest, agent]] {
        let result = tree
            .cmd()
            .args(["--format", "json"])
            .args(inputs)
            .assert()
            .success();
        let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
        assert!(
            report["files_checked"]
                .as_array()
                .unwrap()
                .contains(&json!({"path": agent, "kind": "prompt"})),
            "{report}"
        );
        assert_eq!(report["findings"], json!([]), "{report}");
    }

    tree.file(
        "agents/review/.antigravity-plugin/plugin.json",
        r#"{"name":"local"}"#,
    );
    let local_agent = "agents/review/agents/local.md";
    tree.file(local_agent, "---\nname: local\n---\nReview the files.\n");
    let result = tree
        .cmd()
        .args(["--format", "json", manifest, agent, local_agent])
        .assert()
        .success();
    let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{report}");
    assert_eq!(findings[0]["path"], local_agent, "{report}");
    assert_eq!(findings[0]["host"], "antigravity", "{report}");
    assert_eq!(findings[0]["rule"], "WLS011", "{report}");
}

#[test]
fn invalid_inputs_are_reported_even_with_allow_empty() {
    let tree = Project::new();
    tree.git_dir(".");

    for (args, what, path) in [
        (&["--allow-empty", "missing.md"][..], "input", "missing.md"),
        (
            &["--allow-empty", "--root", "missing-root"][..],
            "scan root",
            "missing-root",
        ),
    ] {
        // The system words the reason differently on Windows; the error number is the same.
        tree.cmd().args(args).assert().code(2).stderr(
            predicate::str::starts_with(format!("weaft-lint: cannot inspect {what} "))
                .and(predicate::str::contains(format!("{path}: ")))
                .and(predicate::str::ends_with("(os error 2)\n")),
        );
    }
}

#[test]
fn invalid_utf8_file_is_reported_even_with_allow_empty() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("invalid.md", [0xff]);

    tree.cmd()
        .args(["--allow-empty", "invalid.md"])
        .assert()
        .code(2)
        .stderr(unreadable_text("invalid.md"));
}

#[test]
fn invalid_utf8_discovered_file_is_reported_even_with_allow_empty() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", [0xff]);

    tree.cmd()
        .arg("--allow-empty")
        .assert()
        .code(2)
        .stderr(unreadable_text("AGENTS.md"));
}

#[test]
fn version_prints_package_version() {
    let tree = Project::new();
    tree.git_dir(".");

    tree.cmd()
        .arg("--version")
        .assert()
        .success()
        .stdout(concat!("weaft-lint ", env!("CARGO_PKG_VERSION"), "\n"));
}

#[cfg(unix)]
#[test]
fn a_link_to_a_regular_file_is_checked_under_its_installed_name() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("prompts/x.md", "# Instructions\n");
    tree.symlink("AGENTS.md", "prompts/x.md");

    tree.cmd()
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[cfg(unix)]
#[test]
fn explicit_files_under_aliases_of_the_selected_root_are_checked_once() {
    let tree = Project::new();
    tree.git_dir("checkout");
    tree.file("checkout/prompts/x.md", "# Instructions\n");
    tree.symlink("checkout/AGENTS.md", "checkout/prompts/x.md");
    tree.symlink("alias", "checkout");
    tree.symlink("other", "checkout");

    tree.cmd()
        .args(["--root", "alias", "other/AGENTS.md"])
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");

    tree.cmd()
        .args(["--root", "alias", "alias/AGENTS.md", "other/AGENTS.md"])
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");

    tree.file("checkout/prompts/x.md", [0xff]);

    tree.cmd()
        .args(["--root", "alias", "other/AGENTS.md"])
        .assert()
        .code(2)
        .stderr(unreadable_text("AGENTS.md"));
}

#[cfg(unix)]
#[test]
fn explicit_directory_alias_of_the_selected_root_discovers_the_installed_file() {
    let tree = Project::new();
    tree.git_dir("checkout");
    tree.file("checkout/prompts/x.md", "# Instructions\n");
    tree.symlink("checkout/AGENTS.md", "checkout/prompts/x.md");
    tree.symlink("alias", "checkout");
    tree.symlink("other", "checkout");

    tree.cmd()
        .args(["--root", "alias", "other"])
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}
