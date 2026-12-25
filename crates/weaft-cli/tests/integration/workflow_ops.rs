//! Portable workflow instructions through the public preview command.

#![allow(clippy::unwrap_used)]

use crate::support::template_imports::flat_stderr;
use crate::support::weaft;
use assert_cmd::Command;

use predicates::prelude::*;

use std::fs;

fn preview(body: &str) -> (tempfile::TempDir, Command) {
    let project = tempfile::tempdir().unwrap();
    fs::write(
        project.path().join("weaft.yaml"),
        "name: workflow\nversion: 0.1.0\n",
    )
    .unwrap();
    fs::create_dir(project.path().join("skills")).unwrap();
    fs::write(
        project.path().join("skills/workflow.md"),
        format!("---\nname: workflow\ndescription: Review a plan.\n---\n{body}"),
    )
    .unwrap();
    let mut command = weaft();
    command
        .current_dir(project.path())
        .args(["preview", "--target", "claude-code"]);
    (project, command)
}

#[test]
fn confirmation_gates_the_action_on_an_affirmative_reply() {
    let (_project, mut command) = preview(
        r#"{% from "weaft/ops.j2" import confirm, require_approval %}
{% call confirm("Apply the plan?") %}Run the approved changes.{% endcall %}
{% call require_approval("Publish the result?") %}Publish the report.{% endcall %}"#,
    );
    let result = command.assert().success();
    let content = String::from_utf8_lossy(&result.get_output().stdout);
    assert!(content.contains("AskUserQuestion"), "{content}");
    assert!(
        content.contains("Wait for an explicit affirmative"),
        "{content}"
    );
    assert!(content.contains("If the user declines"), "{content}");
    let gate = content.find("Only after approval").unwrap();
    assert!(gate < content.find("Run the approved changes.").unwrap());
    assert!(content.contains("Publish the report."), "{content}");
}

#[test]
fn requiring_enforcement_from_prose_fails_the_render() {
    for (invocation, operation) in [
        ("readonly(enforce=true)", "readonly"),
        (
            r#"restrict_tools(["read_file"], enforce=true)"#,
            "restrict_tools",
        ),
        (
            r#"require_approval("Apply the plan?", enforce=true)"#,
            "require_approval",
        ),
    ] {
        let (_project, mut command) = preview(&format!(
            r#"{{% from "weaft/ops.j2" import readonly, restrict_tools, require_approval %}}
{{{{ {invocation} }}}}"#,
        ));
        let result = command.assert().code(1);
        let log = flat_stderr(result.get_output());
        assert!(
            log.contains(&format!(
                "invalid operation: claude-code: {operation} requires host enforcement; \
                 this operation emits instructions only"
            )),
            "{operation}: {log}"
        );
    }
}

#[test]
fn choice_planning_and_context_macros_render_the_supplied_details() {
    let (_project, mut command) = preview(
        r#"{% from "weaft/ops.j2" import choose, ask_many, task_blocked, restore_context %}
{{ choose("Pick a scope", ["local", "global"], recommended="local") }}
{{ ask_many(["What is the deadline?", {"question": "Which files?", "options": ["notes.md", "plan.md"], "multi": true}]) }}
{{ task_blocked("Migrate data", "Waiting for a backup") }}
{{ restore_context("notes/checkpoint.md") }}"#,
    );
    command
        .assert()
        .success()
        .stdout(predicate::str::contains("Recommend \"local\""))
        .stdout(predicate::str::contains("What is the deadline?"))
        .stdout(predicate::str::contains("select more than one option"))
        .stdout(predicate::str::contains("Waiting for a backup"))
        .stdout(predicate::str::contains("notes/checkpoint.md"));
}

#[test]
fn structured_questions_can_allow_chat_or_require_a_tool() {
    for fallback in ["chat", "error"] {
        let (project, _) = preview(&format!(
            r#"{{% from "weaft/ops.j2" import ask %}}
{{{{ ask("Pick a scope", fallback="{fallback}") }}}}"#
        ));
        let mut command = weaft();
        command
            .current_dir(project.path())
            .args(["preview", "--target", "agents-md"]);
        if fallback == "chat" {
            command
                .assert()
                .success()
                .stdout(predicate::str::contains("Pick a scope"))
                .stderr(predicate::str::contains("WLT006"));
        } else {
            let result = command.assert().code(1);
            let log = flat_stderr(result.get_output());
            assert!(
                log.contains("invalid operation: agents-md: structured question unavailable"),
                "{log}"
            );
        }
    }
}
