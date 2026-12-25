//! Profile resolution through emitted metadata and source lint.

#![allow(clippy::unwrap_used)]

use assert_cmd::Command;

use predicates::prelude::*;

use crate::support::template_imports::flat_stderr;

use std::fs;

use std::path::Path;

fn project(host: &str, mapping: &str, role: &str, body: &str) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    fs::write(
        project.path().join("weaft.yaml"),
        format!("name: profiles-test\nversion: 0.1.0\ntargets: {{supported: [{host}]}}\n{mapping}"),
    )
    .unwrap();
    fs::create_dir(project.path().join("agents")).unwrap();
    fs::write(
        project.path().join("agents/reviewer.md"),
        format!(
            "---\nname: reviewer\ndescription: Inspect the final changes.\n{role}\n---\n{body}"
        ),
    )
    .unwrap();
    project
}

fn weaft(project: &Path) -> Command {
    let mut command = crate::support::weaft();
    command.current_dir(project);
    command
}

/// Runs `weaft <args>` expecting exit 1 and returns the whitespace-flattened diagnostics.
fn failure(project: &Path, args: &[&str]) -> String {
    let output = weaft(project)
        .args(args)
        .assert()
        .code(1)
        .get_output()
        .clone();
    flat_stderr(&output)
}

#[test]
fn codex_build_serializes_the_native_override_and_independently_selected_effort() {
    let project = project(
        "codex",
        "model_profiles:\n  standard:\n    codex: {model: project-pin, reasoning_effort: medium}",
        "model_tier: standard\nreasoning_effort: high\ntargets:\n  codex: {model: role-pin}",
        r#"{% from "weaft/ops.j2" import model, reasoning_effort %}Inspect the changes with {{ model() }} at {{ reasoning_effort() }} effort."#,
    );

    weaft(project.path()).arg("build").assert().success();
    let output = project
        .path()
        .join("dist/codex/.codex/agents/reviewer.toml");
    let agent = fs::read_to_string(output).unwrap();
    assert!(agent.contains("model = \"role-pin\""), "{agent}");
    assert!(
        agent.contains("model_reasoning_effort = \"high\""),
        "{agent}"
    );
    assert!(
        agent.contains("Inspect the changes with role-pin at high effort."),
        "{agent}"
    );
    weaft(project.path())
        .arg("lint")
        .assert()
        .success()
        .stderr(predicate::str::contains("model_tier").not())
        .stderr(predicate::str::contains("reasoning_effort").not());
}

#[test]
fn invalid_mapping_fails_build_and_lint_with_the_role_and_host() {
    let project = project("codex", "", "model_tier: advanced", "Inspect the changes.");
    for subcommand in ["build", "lint", "preview", "tokens"] {
        let log = failure(project.path(), &[subcommand]);
        assert!(
            log.contains(
                "model profile for subagent `reviewer` on codex: no model mapping for tier `advanced`"
            ),
            "{subcommand}: {log}"
        );
    }
    assert!(!project.path().join("dist/codex").exists());
}

#[test]
fn antigravity_accepts_the_profile_pin_but_keeps_its_restriction_guard() {
    let mapping = "model_profiles:\n  advanced:\n    antigravity: {model: flash}";
    let role = "model_tier: advanced\ntargets:\n  antigravity: {model: pro}";
    let permitted = project("antigravity", mapping, role, "Inspect the changes.");
    weaft(permitted.path())
        .args(["preview", "--target", "antigravity"])
        .assert()
        .success()
        .stdout(predicate::str::contains("model: pro"));

    let rejected = project(
        "antigravity",
        mapping,
        &format!("{role}\nreadonly: true"),
        "Inspect the changes.",
    );
    let log = failure(rejected.path(), &["preview", "--target", "antigravity"]);
    assert!(
        log.contains(
            "error[WLC018 antigravity-restriction]: `antigravity` cannot represent the authored \
             `readonly` restriction; read-only mode requires verified Antigravity workspace enforcement"
        ),
        "{log}"
    );
}

#[test]
fn delegation_checks_installed_pins_before_spawning() {
    let project = project(
        "codex",
        "model_profiles:\n  standard:\n    codex: {model: project-pin, reasoning_effort: medium}",
        "model_tier: standard",
        "Inspect the changes.",
    );
    fs::create_dir(project.path().join("skills")).unwrap();
    let skill = project.path().join("skills/inspect.md");
    let write_call = |arguments: &str| {
        fs::write(
            &skill,
            format!(
                r#"---
name: inspect
description: Review the changes.
---
{{% from "weaft/ops.j2" import delegate %}}
{{{{ delegate("reviewer","Inspect the diff", {arguments}) }}}}"#
            ),
        )
        .unwrap();
    };
    for (argument, reason) in [
        ("model='advanced'", "model conflict for reviewer: advanced"),
        ("effort='high'", "effort conflict for reviewer: high"),
    ] {
        write_call(argument);
        let log = failure(project.path(), &["preview"]);
        assert!(
            log.contains(&format!("invalid operation: codex: {reason}")),
            "{argument}: {log}"
        );
    }
    write_call("model='standard', effort='medium'");
    weaft(project.path())
        .arg("preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("project-pin"))
        .stdout(predicate::str::contains("installed pins"))
        .stdout(predicate::str::contains("before spawning"));
}

#[test]
fn explicit_tiers_cannot_select_inheritance() {
    let project = project(
        "claude-code",
        "",
        "model_tier: standard\nmodel: inherit",
        "Inspect.",
    );
    let log = failure(project.path(), &["preview"]);
    assert!(
        log.contains(
            "model profile for subagent `reviewer` on claude-code: model_tier standard cannot select inherit"
        ),
        "{log}"
    );
}

#[test]
fn legacy_flagship_pins_require_explicit_launch_approval() {
    let project = project("claude-code", "", "model: fable", "Inspect.");
    fs::create_dir(project.path().join("skills")).unwrap();
    fs::write(
        project.path().join("skills/inspect.md"),
        r#"---
name: inspect
description: Inspect changes.
---
{% from "weaft/ops.j2" import delegate %}
{{ delegate("reviewer","Inspect the changes") }}"#,
    )
    .unwrap();
    weaft(project.path())
        .arg("preview")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Require explicit user selection of the flagship tier",
        ));
}

#[test]
fn codex_dispatch_requires_explicit_flagship_selection() {
    let root = project(
        "codex",
        "model_profiles:\n  flagship:\n    codex: {model: flagship-pin}",
        "model_tier: flagship",
        "Inspect.",
    );
    fs::create_dir(root.path().join("skills")).unwrap();
    fs::write(
        root.path().join("skills/inspect.md"),
        r#"---
name: inspect
description: Inspect the changes.
---
{{ dispatch("reviewer") }}"#,
    )
    .unwrap();
    weaft(root.path())
        .arg("preview")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Require explicit user selection of the flagship tier",
        ))
        .stdout(predicate::str::contains("flagship-pin"));
}
