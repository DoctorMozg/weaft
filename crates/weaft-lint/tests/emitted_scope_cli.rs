//! Emitted-tree scans: `exclude` prefixes, unreadable files and linked files.

#![cfg(unix)]
#![allow(clippy::unwrap_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;
#[expect(dead_code, reason = "this suite does not use the scan helper")]
mod pin;

use pin::{lines, repo, report};
use serde_json::{Value, json};

const BAD: &str = "---\ndescription: @review\n---\nReview code.\n";
const GOOD: &str = "---\nname: review\ndescription: Review code\n---\nReview code.\n";
const YAML_ERROR: &str = "Invalid YAML frontmatter: found character that cannot start any token at line 2 column 14, while scanning for the next token";

fn emitted(tree: &common::Tree) -> (i32, Value) {
    report(tree, &["--emitted", "claude-code", "out"])
}

fn checked_paths(report: &Value) -> Vec<&str> {
    report["files_checked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect()
}

/// The frontmatter error for a broken prompt file; agents are errors, skills warnings.
fn invalid(path: &str) -> String {
    let severity = if path.starts_with("agents/") {
        "error"
    } else {
        "warning"
    };
    format!("WLS004 {severity} claude-code {path}:2:14: {YAML_ERROR}")
}

struct ExcludeRow<'a> {
    name: &'a str,
    exclude: &'a str,
    code: i32,
    files: &'a [&'a str],
    broken: &'a [&'a str],
}

const EXCLUDE_ROWS: &[ExcludeRow<'static>] = &[
    ExcludeRow {
        name: "no exclude",
        exclude: "",
        code: 1,
        files: &[
            "CLAUDE.md",
            "agents/review.md",
            "skills/a/SKILL.md",
            "skills/b/SKILL.md",
        ],
        broken: &["agents/review.md", "skills/a/SKILL.md", "skills/b/SKILL.md"],
    },
    ExcludeRow {
        name: "directory prefix with a slash",
        exclude: "exclude = [\"skills/a/\"]\n",
        code: 1,
        files: &["CLAUDE.md", "agents/review.md", "skills/b/SKILL.md"],
        broken: &["agents/review.md", "skills/b/SKILL.md"],
    },
    ExcludeRow {
        name: "directory prefix without a slash",
        exclude: "exclude = [\"skills/a\"]\n",
        code: 1,
        files: &["CLAUDE.md", "agents/review.md", "skills/b/SKILL.md"],
        broken: &["agents/review.md", "skills/b/SKILL.md"],
    },
    ExcludeRow {
        name: "two single files",
        exclude: "exclude = [\"agents/review.md\", \"CLAUDE.md\"]\n",
        code: 0,
        files: &["skills/a/SKILL.md", "skills/b/SKILL.md"],
        broken: &["skills/a/SKILL.md", "skills/b/SKILL.md"],
    },
    ExcludeRow {
        name: "a whole top-level directory",
        exclude: "exclude = [\"skills/\"]\n",
        code: 1,
        files: &["CLAUDE.md", "agents/review.md"],
        broken: &["agents/review.md"],
    },
];

#[test]
fn exclude_prefixes_are_relative_to_the_emitted_root() {
    for row in EXCLUDE_ROWS {
        let tree = repo();
        tree.file("out/skills/a/SKILL.md", BAD);
        tree.file("out/skills/b/SKILL.md", BAD);
        tree.file("out/agents/review.md", BAD);
        tree.file("out/CLAUDE.md", "Project instructions.\n");
        tree.file("weaft-lint.toml", format!("version = 1\n{}", row.exclude));

        let (code, report) = emitted(&tree);

        let findings: Vec<String> = row.broken.iter().map(|path| invalid(path)).collect();
        assert_eq!(code, row.code, "{}", row.name);
        assert_eq!(checked_paths(&report), row.files, "{}", row.name);
        assert_eq!(lines(&report), findings, "{}", row.name);
    }
}

#[test]
fn links_inside_the_tree_are_followed_and_unresolvable_links_are_ignored() {
    let tree = repo();
    tree.file("out/skills/ok/SKILL.md", GOOD);
    tree.file("out/real.md", "not json");
    for (link, target) in [
        ("out/skills/lnk/SKILL.md", "../ok/SKILL.md"),
        ("out/agents/dangling.md", "nowhere.md"),
        ("out/agents/dir.md", "../skills"),
        ("out/.claude/settings.json", "../real.md"),
    ] {
        let path = tree.path().join(link);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, path).unwrap();
    }

    let (code, report) = emitted(&tree);

    assert_eq!(code, 0);
    assert_eq!(
        checked_paths(&report),
        [
            ".claude/settings.json",
            "skills/lnk/SKILL.md",
            "skills/ok/SKILL.md"
        ]
    );
    assert_eq!(
        lines(&report),
        [
            "WLH001 warning claude-code .claude/settings.json:1:2: Malformed hook JSON: expected ident at line 1 column 2"
        ]
    );
    assert_eq!(report["skipped"], json!([]));
}

/// Superusers read any file, so the failure cannot be provoked for them.
#[expect(
    clippy::print_stderr,
    reason = "a privileged run must say why it skipped"
)]
fn skip_notice(path: &str) {
    eprintln!("skipped {path}: the process can read mode 000 files");
}

fn unreadable(tree: &common::Tree, path: &str, contents: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;

    tree.file(path, contents);
    let full = tree.path().join(path);
    std::fs::set_permissions(&full, std::fs::Permissions::from_mode(0o000)).unwrap();
    std::fs::read(&full).is_err()
}

#[test]
fn unreadable_prompt_files_abort_the_scan_with_a_read_error() {
    for path in ["out/CLAUDE.md", "out/agents/a.md", "out/skills/s/SKILL.md"] {
        let tree = repo();
        if !unreadable(&tree, path, GOOD) {
            skip_notice(path);
            return;
        }

        let (code, report) = emitted(&tree);

        let message = format!(
            "cannot read file {}/{path}: Permission denied (os error 13)",
            tree.path().display()
        );
        assert_eq!(code, 2, "{path}");
        assert_eq!(
            report,
            json!({"version": 1, "error": {"message": message}}),
            "{path}"
        );
    }
}

#[test]
fn unreadable_settings_and_plugin_manifests_are_skipped_with_a_reason() {
    for (path, rel) in [
        ("out/.claude/settings.json", ".claude/settings.json"),
        (
            "out/plugins/p/.claude-plugin/plugin.json",
            "plugins/p/.claude-plugin/plugin.json",
        ),
    ] {
        let tree = repo();
        if !unreadable(&tree, path, "{}") {
            skip_notice(path);
            return;
        }

        let (code, report) = emitted(&tree);

        assert_eq!(code, 0, "{path}");
        assert_eq!(report["findings"], json!([]), "{path}");
        assert_eq!(report["files_checked"], json!([]), "{path}");
        assert_eq!(
            report["skipped"],
            json!([{"path": rel, "reason": "file could not be read"}]),
            "{path}"
        );
    }
}

#[test]
fn invalid_utf8_aborts_for_prompt_files_and_is_skipped_for_configuration() {
    let tree = repo();
    tree.file("out/agents/a.md", [0xff]);
    let (code, report) = emitted(&tree);
    let message = format!(
        "cannot read file {}/out/agents/a.md: stream did not contain valid UTF-8",
        tree.path().display()
    );
    assert_eq!(code, 2);
    assert_eq!(report, json!({"version": 1, "error": {"message": message}}));

    let tree = repo();
    tree.file("out/.claude/settings.json", [0xff]);
    tree.file("out/plugins/p/.claude-plugin/plugin.json", [0xff]);
    let (code, report) = emitted(&tree);
    assert_eq!(code, 0);
    assert_eq!(
        report["skipped"],
        json!([
            {"path": ".claude/settings.json", "reason": "file contents are not valid UTF-8"},
            {
                "path": "plugins/p/.claude-plugin/plugin.json",
                "reason": "file contents are not valid UTF-8"
            }
        ])
    );
}
