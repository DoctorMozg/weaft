//! CLI checks for repository discovery and explicit inputs.

mod common;

use common::Tree;
use predicates::prelude::*;

#[test]
fn empty_scan_requires_allow_empty() {
    let tree = Tree::new();
    tree.git_dir(".");

    tree.cmd()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no files"));

    tree.cmd().arg("--allow-empty").assert().success();
}

#[test]
fn git_file_marks_the_root_when_called_from_a_subdirectory() {
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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
    let tree = Tree::new();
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
fn invalid_inputs_are_reported_even_with_allow_empty() {
    let tree = Tree::new();
    tree.git_dir(".");

    for (args, path) in [
        (&["--allow-empty", "missing.md"][..], "missing.md"),
        (
            &["--allow-empty", "--root", "missing-root"][..],
            "missing-root",
        ),
    ] {
        tree.cmd()
            .args(args)
            .assert()
            .code(2)
            .stderr(predicate::str::contains(path));
    }
}

#[test]
fn invalid_utf8_file_is_reported_even_with_allow_empty() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("invalid.md", [0xff]);

    tree.cmd()
        .args(["--allow-empty", "invalid.md"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid.md"));
}

#[test]
fn invalid_utf8_discovered_file_is_reported_even_with_allow_empty() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", [0xff]);

    tree.cmd()
        .arg("--allow-empty")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("AGENTS.md"));
}

#[test]
fn version_declares_the_preview_contract() {
    let tree = Tree::new();
    tree.git_dir(".");

    tree.cmd()
        .arg("--version")
        .assert()
        .success()
        .stdout(concat!(
            "weaft-lint 0.1.0 ",
            "(preview: every contract may change before the first crates.io release)\n",
        ));
}

#[cfg(unix)]
#[test]
fn a_link_to_a_regular_file_is_checked_under_its_installed_name() {
    let tree = Tree::new();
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
    let tree = Tree::new();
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
        .stderr(predicate::str::contains("/AGENTS.md"));
}

#[cfg(unix)]
#[test]
fn explicit_directory_alias_of_the_selected_root_discovers_the_installed_file() {
    let tree = Tree::new();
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
