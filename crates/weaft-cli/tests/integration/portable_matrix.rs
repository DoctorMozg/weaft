//! Compile the portable reference workflow through the public CLI.

#![allow(clippy::unwrap_used)]

use crate::support::weaft;
use assert_cmd::Command;

use predicates::prelude::*;

use std::collections::BTreeMap;

use std::fs;

use std::path::{Path, PathBuf};

use tempfile::tempdir;

const PRIMARY_HOSTS: [(&str, &str, &str); 3] = [
    ("claude-code", "Task", "agents/pipeline-advisor.md"),
    (
        "codex",
        "spawn_agent",
        ".codex/agents/pipeline-advisor.toml",
    ),
    (
        "antigravity",
        "invoke_subagent",
        ".agents/agents/pipeline-advisor.md",
    ),
];

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/portable-operations")
}

fn build(project: &Path, out: &Path, t3: bool) -> Command {
    let mut command = weaft();
    command
        .args(["build", "--manifest-path"])
        .arg(project)
        .args(["--param", if t3 { "t3=true" } else { "t3=false" }, "--out"])
        .arg(out);
    command
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn assert_approval_before(body: &str, action: &str) {
    let (before, after) = body
        .split_once("Only after approval:")
        .unwrap_or_else(|| panic!("{body}"));
    assert!(before.contains("Wait for an explicit affirmative reply"));
    assert!(before.contains("does not reply, stop."));
    assert!(before.contains("declines"));
    assert!(!before.contains(action), "{body}");
    assert!(after.contains(action), "{body}");
}

#[test]
fn default_triage_uses_the_installed_advisor_or_reports_an_inline_fallback() {
    let out = tempdir().unwrap();
    build(&example(), out.path(), false).assert().success();

    for (host, path) in [
        ("claude-code", "skills/triage-ticket/SKILL.md"),
        ("cursor", "rules/triage-ticket.mdc"),
        ("agents-md", "AGENTS.md"),
        ("opencode", ".opencode/skills/triage-ticket/SKILL.md"),
        ("codex", ".agents/skills/triage-ticket/SKILL.md"),
        ("antigravity", ".agents/skills/triage-ticket/SKILL.md"),
        ("pi", ".pi/skills/triage-ticket/SKILL.md"),
    ] {
        let install = out.path().join(host);
        let body = read(&install.join(path));
        assert!(body.contains("Who is affected?"), "{host}: {body}");
        assert!(!body.contains("delegate_task"), "{host}: {body}");
        if let Some((_, tool, advisor)) = PRIMARY_HOSTS.iter().find(|(id, ..)| *id == host) {
            assert_approval_before(&body, &format!("Use `{tool}`"));
            assert!(body.contains(advisor), "{host}: {body}");
            assert!(
                body.contains("Require a completed result."),
                "{host}: {body}"
            );
            let role = read(&install.join(advisor));
            assert!(role.contains("without modifying files or external state"));
            assert!(role.contains("Recommend a priority and explain why."));
        } else {
            assert_approval_before(&body, "Perform this task yourself:");
        }
        assert!(body.contains("Check the proposed priority against the reported impact."));
    }
}

fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            for (relative, bytes) in tree(&entry.path()) {
                files.insert(PathBuf::from(entry.file_name()).join(relative), bytes);
            }
        } else {
            files.insert(
                PathBuf::from(entry.file_name()),
                fs::read(entry.path()).unwrap(),
            );
        }
    }
    files
}

#[test]
fn t3_triage_checks_the_launcher_before_use_and_builds_deterministically() {
    let out = tempdir().unwrap();
    let repeat = tempdir().unwrap();
    for destination in [&out, &repeat] {
        build(&example(), destination.path(), true)
            .assert()
            .success();
    }

    for (host, native_tool, advisor) in PRIMARY_HOSTS {
        let install = out.path().join(host);
        let path = if host == "claude-code" {
            "skills/triage-ticket/SKILL.md"
        } else {
            ".agents/skills/triage-ticket/SKILL.md"
        };
        let body = read(&install.join(path));
        assert_approval_before(&body, "delegate_task");
        assert!(
            body.contains("check its schema before use"),
            "{host}: {body}"
        );
        assert!(
            body.contains("Stop if the launcher is unavailable"),
            "{host}: {body}"
        );
        assert!(
            !body.contains(&format!("Use `{native_tool}`")),
            "{host}: {body}"
        );
        assert!(
            body.contains("Recommend a priority and explain why."),
            "{host}: {body}"
        );
        assert!(install.join(advisor).is_file());
    }

    let first = tree(out.path());
    let second = tree(repeat.path());
    assert_eq!(
        first.keys().collect::<Vec<_>>(),
        second.keys().collect::<Vec<_>>()
    );
    for (path, bytes) in first {
        assert!(
            second.get(&path) == Some(&bytes),
            "{} changed",
            path.display()
        );
    }
}

#[test]
fn missing_advisor_emits_a_diagnostic_and_never_attempts_to_dispatch() {
    let source = tempdir().unwrap();
    let out = tempdir().unwrap();
    let skill = "skills/triage-ticket/SKILL.md";
    fs::create_dir_all(source.path().join("skills/triage-ticket")).unwrap();
    for path in ["weaft.yaml", skill] {
        fs::copy(example().join(path), source.path().join(path)).unwrap();
    }

    for t3 in [false, true] {
        let destination = out.path().join(t3.to_string());
        build(source.path(), &destination, t3)
            .args(["--target", "codex"])
            .assert()
            .success()
            .stderr(predicate::str::contains(
                "using inline fallback for pipeline-advisor",
            ));
        let body = read(&destination.join("codex/.agents").join(skill));
        assert_approval_before(&body, "Perform this task yourself:");
        assert!(!body.contains("spawn_agent"), "{body}");
        assert!(!body.contains("delegate_task"), "{body}");
    }
}
