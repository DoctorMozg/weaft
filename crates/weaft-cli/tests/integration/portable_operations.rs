//! Portable operations through the public CLI.

use assert_cmd::Command;

use predicates::prelude::*;

use crate::support::template_imports::flat_stderr;

use std::fs;

use tempfile::{TempDir, tempdir};

fn project(hosts: &str, body: &str) -> TempDir {
    let root = tempdir().unwrap();
    fs::create_dir(root.path().join("skills")).unwrap();
    fs::write(
        root.path().join("weaft.yaml"),
        format!("name: portable-ops\nversion: 0.1.0\ntargets: {{supported: [{hosts}]}}\n"),
    )
    .unwrap();
    fs::write(
        root.path().join("skills/portable-ops.md"),
        format!("---\nname: portable-ops\ndescription: Run portable operations.\n---\n{body}\n"),
    )
    .unwrap();
    root
}

fn reviewer(root: &TempDir) {
    fs::create_dir(root.path().join("agents")).unwrap();
    fs::write(
        root.path().join("agents/reviewer.md"),
        "---\nname: reviewer\ndescription: Review a change.\ntargets: {supported: [claude-code]}\n---\nCheck the change.\n",
    )
    .unwrap();
}

fn weaft(root: &TempDir, command: &str) -> Command {
    let mut cli = crate::support::weaft();
    cli.args([command, "--manifest-path"])
        .arg(root.path())
        .current_dir(root.path());
    cli
}

/// Runs `weaft <args>` expecting exit 1 and returns the whitespace-flattened diagnostics.
fn render_error(root: &TempDir, args: &[&str]) -> String {
    let output = weaft(root, args[0])
        .args(&args[1..])
        .assert()
        .code(1)
        .get_output()
        .clone();
    // miette may wrap inside a path such as `weaft/ops.j2`.
    flat_stderr(&output).replace("/ ", "/")
}

#[test]
fn queries_see_forward_references_after_host_filtering() {
    let root = project(
        "claude-code, cursor",
        r#"{% from "weaft/ops.j2" import supports, available %}
Ask capability: {% if supports("ask") %}supported{% else %}unavailable{% endif %}
Reviewer role: {% if available("subagent", "reviewer") %}available{% else %}unavailable{% endif %}"#,
    );
    reviewer(&root);

    let out = root.path().join("dist");
    weaft(&root, "build")
        .arg("--out")
        .arg(&out)
        .assert()
        .success();
    let claude = fs::read_to_string(out.join("claude-code/skills/portable-ops/SKILL.md")).unwrap();
    assert!(claude.contains("Ask capability: supported"), "{claude}");
    assert!(claude.contains("Reviewer role: available"), "{claude}");

    weaft(&root, "preview")
        .args(["--target", "cursor"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Reviewer role: unavailable"));
    weaft(&root, "lint").assert().success();
    weaft(&root, "tokens")
        .assert()
        .success()
        .stdout(predicate::str::contains("portable-ops:"));
}

#[test]
fn confirm_call_block_preserves_the_prompt_and_gated_body() {
    let root = project(
        "claude-code",
        r#"{% from "weaft/ops.j2" import confirm %}
{% call confirm("Deploy?") %}
Deploy the approved revision.
{% endcall %}"#,
    );

    weaft(&root, "preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("Deploy?"))
        .stdout(predicate::str::contains("Deploy the approved revision."))
        .stdout(predicate::str::is_match("(?i)\\b(wait|affirmative|approval)\\b").unwrap());
}

#[test]
fn delegate_uses_native_role_when_available_and_reports_inline_fallback() {
    let root = project(
        "claude-code, agents-md",
        r#"{% from "weaft/ops.j2" import delegate %}
{{ delegate("reviewer", "Check the revision", fallback="inline") }}"#,
    );
    reviewer(&root);

    weaft(&root, "preview")
        .args(["--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("reviewer"))
        .stdout(predicate::str::contains("Check the revision"));
    weaft(&root, "preview")
        .args(["--target", "agents-md"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Check the revision"))
        .stderr(predicate::str::contains("inline"))
        .stderr(predicate::str::contains("agents-md"))
        .stderr(predicate::str::contains("portable-ops"));
}

#[test]
fn required_role_fails_on_all_rendering_commands() {
    let root = project(
        "claude-code",
        r#"{% from "weaft/ops.j2" import delegate %}
{{ delegate("missing-reviewer", "Check the revision") }}"#,
    );

    for command in ["build", "preview", "lint", "tokens"] {
        let log = render_error(&root, &[command]);
        assert!(
            log.contains(
                "invalid operation: claude-code: missing-reviewer: required subagent unavailable"
            ),
            "{command}: {log}"
        );
    }
}

#[test]
fn inline_fallback_cannot_satisfy_independent_review() {
    let root = project(
        "agents-md",
        r#"{% from "weaft/ops.j2" import delegate %}
{{ delegate("reviewer", "Check the revision", fallback="inline", independent=true) }}"#,
    );
    reviewer(&root);

    let log = render_error(&root, &["preview"]);
    assert!(
        log.contains(
            "invalid operation: agents-md: independent delegation unavailable for reviewer"
        ),
        "{log}"
    );
}

#[test]
fn required_worktree_explains_the_missing_launch_contract() {
    let root = project(
        "codex, antigravity",
        r#"{% from "weaft/ops.j2" import delegate %}
{{ delegate("reviewer", "Check the revision", isolation="worktree", fallback="inline") }}"#,
    );
    reviewer(&root);

    for host in ["codex", "antigravity"] {
        let log = render_error(&root, &["build", "--target", host]);
        assert!(
            log.contains(&format!(
                "template render failed for {host}: portable-ops invalid operation: {host}: \
                 reviewer: worktree isolation requires a verified launcher for this host. \
                 No shared or inline fallback is available."
            )),
            "{host}: {log}"
        );
    }
    assert!(!root.path().join("dist").exists());
}

#[test]
fn claude_worktree_uses_native_agent_and_requires_the_approved_base() {
    let root = project(
        "claude-code",
        r#"{% from "weaft/ops.j2" import delegate, supports %}
{% if supports("delegate_worktree") %}Native worktree supported.{% endif %}
{{ delegate("reviewer", "Check the revision", isolation="worktree") }}"#,
    );
    reviewer(&root);

    weaft(&root, "preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("Native worktree supported."))
        .stdout(predicate::str::contains("`Agent`"))
        .stdout(predicate::str::contains("`isolation: \"worktree\"`"))
        .stdout(predicate::str::contains("`worktree.baseRef`"))
        .stdout(predicate::str::contains("approved commit"))
        .stdout(predicate::str::contains("Check the revision"));
}

#[test]
fn worktree_delegation_cannot_fall_back_to_inline_work() {
    let root = project(
        "claude-code",
        r#"{% from "weaft/ops.j2" import delegate %}
{{ delegate("missing-reviewer", "Check the revision", isolation="worktree", fallback="inline") }}"#,
    );

    let log = render_error(&root, &["preview"]);
    assert!(
        log.contains(
            "invalid operation: claude-code: missing-reviewer: required subagent unavailable"
        ),
        "{log}"
    );
}

#[test]
fn worktree_delegation_is_unverified_inside_a_claude_agent() {
    let root = project("claude-code", "A starter skill.");
    reviewer(&root);
    fs::write(
        root.path().join("agents/reviewer.md"),
        r#"---
name: reviewer
description: Review a change.
---
{% from "weaft/ops.j2" import delegate %}
{{ delegate("other-reviewer", "Review the plan", isolation="worktree") }}
"#,
    )
    .unwrap();

    let log = render_error(&root, &["preview"]);
    assert!(
        log.contains(
            "template render failed for claude-code: reviewer invalid operation: claude-code: \
             other-reviewer: worktree isolation requires a verified launcher for this host. \
             No shared or inline fallback is available."
        ),
        "{log}"
    );
}

#[test]
fn unknown_operation_is_a_render_error() {
    let root = project(
        "claude-code",
        r#"{% from "weaft/ops.j2" import supports %}
{{ supports("not-an-operation") }}"#,
    );

    let log = render_error(&root, &["preview"]);
    assert!(
        log.contains(
            "template render failed for claude-code: portable-ops invalid operation: \
             unknown operation \"not-an-operation\" for claude-code"
        ),
        "{log}"
    );
}

#[test]
fn skill_path_uses_the_target_layout() {
    let root = project(
        "claude-code",
        r#"{% from "weaft/ops.j2" import skill_path %}
Read {{ skill_path("target-skill") }}."#,
    );
    fs::write(
        root.path().join("skills/target-skill.md"),
        "---\nname: target-skill\ndescription: Target skill.\n---\nA reusable skill.\n",
    )
    .unwrap();

    weaft(&root, "preview")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Read skills/target-skill/SKILL.md.",
        ));
}

#[test]
fn skill_path_rejects_traversal_and_absolute_paths() {
    for path in ["../target-skill", "/target-skill"] {
        let root = project(
            "claude-code",
            &format!(
                "{{% from \"weaft/ops.j2\" import skill_path %}}\n{{{{ skill_path(\"{path}\") }}}}"
            ),
        );

        let log = render_error(&root, &["preview"]);
        assert!(
            log.contains(&format!(
                "template render failed for claude-code: portable-ops invalid operation: \
                 invalid skill reference \"{path}\""
            )),
            "{path}: {log}"
        );
    }
}

#[test]
fn repeated_invocation_is_a_cycle_but_path_queries_are_not() {
    let root = project(
        "claude-code",
        r#"{% from "weaft/ops.j2" import invoke_skill %}
{{ invoke_skill("portable-ops") }}"#,
    );
    let log = render_error(&root, &["build"]);
    assert!(
        log.contains("invalid operation: cyclic operation reference: /skill/portable-ops -> /skill/portable-ops"),
        "{log}"
    );

    let path_query = project(
        "claude-code",
        r#"{% from "weaft/ops.j2" import skill_path %}
Self path: {{ skill_path("portable-ops") }}."#,
    );
    weaft(&path_query, "preview")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Self path: skills/portable-ops/SKILL.md.",
        ));
}

#[test]
fn asset_paths_and_embedded_content_follow_emission() {
    let root = project(
        "claude-code, cursor",
        r#"{% from "weaft/ops.j2" import skill_dir, read_asset %}
{{ skill_dir() }}
{{ read_asset("notes.txt", fallback="embed") }}"#,
    );
    fs::create_dir(root.path().join("assets")).unwrap();
    fs::write(root.path().join("assets/notes.txt"), "Test rubric.").unwrap();
    weaft(&root, "preview")
        .args(["--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("skills/portable-ops/notes.txt"));
    weaft(&root, "preview")
        .args(["--target", "cursor"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Test rubric."));
}

#[test]
fn codex_lifecycle_requires_completed_receipts() {
    let root = project(
        "codex",
        r#"{% from "weaft/ops.j2" import wait, send_message, instructions_path %}
{{ instructions_path() }}
{{ send_message("reviewer", "Check the diff") }}
{{ wait(["reviewer"]) }}"#,
    );
    weaft(&root, "preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("AGENTS.md"))
        .stdout(predicate::str::contains("Check the diff"))
        .stdout(predicate::str::contains("incomplete"));
}

#[test]
fn antigravity_project_instructions_use_root_agents_md() {
    let root = project(
        "antigravity",
        r#"{% from "weaft/ops.j2" import instructions_path, supports %}
{% if supports("instructions_path") %}Project instructions: {{ instructions_path() }}{% endif %}"#,
    );
    weaft(&root, "preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("Project instructions: AGENTS.md"));
}

#[test]
fn instructions_import_the_same_portable_library_as_skills() {
    let root = project("codex", "Inspect.");
    fs::create_dir(root.path().join("instructions")).unwrap();
    fs::write(
        root.path().join("instructions/policy.md"),
        r#"---
name: policy
description: Approval policy.
---
{% from "weaft/ops.j2" import confirm %}
{{ confirm("Continue with deployment?") }}"#,
    )
    .unwrap();
    weaft(&root, "preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("Continue with deployment?"));
}

#[test]
fn companion_assets_resolve_against_the_owning_skill() {
    let root = project("codex", "Inspect.");
    let skill = root.path().join("skills/source");
    fs::create_dir_all(skill.join("phases")).unwrap();
    fs::rename(
        root.path().join("skills/portable-ops.md"),
        skill.join("SKILL.md"),
    )
    .unwrap();
    fs::create_dir(root.path().join("assets")).unwrap();
    fs::write(root.path().join("assets/schema.json"), "{}").unwrap();
    fs::write(
        skill.join("phases/step.md"),
        r#"{% from "weaft/ops.j2" import asset_path %}
{{ asset_path("schema.json") }}"#,
    )
    .unwrap();
    weaft(&root, "build").assert().success();
    let step = fs::read_to_string(
        root.path()
            .join("dist/codex/.agents/skills/portable-ops/phases/step.md"),
    )
    .unwrap();
    assert!(
        step.contains(".agents/skills/portable-ops/schema.json"),
        "{step}"
    );
}

#[test]
fn tokens_rejects_a_required_asset_missing_from_a_companion() {
    let root = project("codex", "Inspect.");
    let skill = root.path().join("skills/source");
    fs::create_dir_all(skill.join("phases")).unwrap();
    fs::rename(
        root.path().join("skills/portable-ops.md"),
        skill.join("SKILL.md"),
    )
    .unwrap();
    fs::write(
        skill.join("phases/step.md"),
        r#"{% from "weaft/ops.j2" import asset_path %}
{{ asset_path("missing.json") }}"#,
    )
    .unwrap();
    let log = render_error(&root, &["tokens"]);
    assert!(
        log.contains(
            "template render failed for codex: portable-ops/phases/step.md invalid operation: \
             codex: unavailable asset \"missing.json\""
        ),
        "{log}"
    );
}

#[test]
fn availability_tracks_artifact_conditions_and_invocation_overrides() {
    let root = project(
        "codex",
        r#"{% from "weaft/ops.j2" import available %}
Skill={{ available("skill", "inspect") | lower }} Role={{ available("subagent", "reviewer") | lower }}"#,
    );
    fs::write(root.path().join("weaft.yaml"), "name: portable-ops\nversion: 0.1.0\ntargets: {supported: [codex]}\nparameters:\n  enabled: {type: bool, default: false}\n").unwrap();
    fs::create_dir(root.path().join("agents")).unwrap();
    for (folder, name) in [("skills", "inspect"), ("agents", "reviewer")] {
        fs::write(root.path().join(format!("{folder}/{name}.md")),format!("---\nname: {name}\ndescription: Inspect the change.\nwhen: params.enabled\n---\nInspect.")).unwrap();
    }
    for enabled in [false, true] {
        weaft(&root, "preview")
            .args(["--param", &format!("enabled={enabled}")])
            .assert()
            .success()
            .stdout(predicate::str::contains(format!(
                "Skill={enabled} Role={enabled}"
            )));
    }
}

const PACKAGED_OPS_MANIFEST: &str = r"name: portable-ops
version: 0.1.0
plugins_dir: plugins
targets: {supported: [claude-code, codex]}
marketplace: {name: portable-ops, owner: {name: Example}}
template_imports:
  - from: weaft/ops.j2
    names: [plugin_root, plugin_manifest, skill_dir, model, launch_mode, supports, tool, tool_label]
model_profiles:
  advanced:
    claude-code: {model: opus}
    codex: {model: gpt-6.2-sol}
";

const PACKAGED_OPS_SKILL: &str = r#"---
name: workflow
description: Run a workflow.
---
Package: {{ plugin_root() }}.
Installed package: {{ plugin_root(scope="runtime") }}.
Installed skill: {{ skill_dir(scope="runtime") }}.
Manifest: {{ plugin_manifest(scope="relative") }}.
Requested pin: {{ model(tier="advanced") }}.
Wait: {{ launch_mode("foreground") }}.
Notify: {{ tool_label("send_message") }}.
Messaging capability: {{ "available" if supports("send_message") else "unavailable" }}.
Discover: {{ tool("tool_search", fallback="tool search") }}.
"#;

#[test]
fn installed_paths_and_explicit_tiers_render_from_project_ops() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("weaft.yaml"), PACKAGED_OPS_MANIFEST).unwrap();
    let plugin = root.path().join("plugins/workflow");
    fs::create_dir_all(plugin.join("skills/workflow")).unwrap();
    fs::write(
        plugin.join("plugin.yaml"),
        "version: 0.1.0\ndescription: Run a workflow.\nauthor: {name: Example}\n",
    )
    .unwrap();
    fs::write(plugin.join("skills/workflow/SKILL.md"), PACKAGED_OPS_SKILL).unwrap();
    for (host, terms) in [
        (
            "claude-code",
            [
                "${CLAUDE_PLUGIN_ROOT}",
                "${CLAUDE_SKILL_DIR}",
                ".claude-plugin/plugin.json",
                "opus",
                "run_in_background: false",
                "SendMessage",
                "Messaging capability: unavailable",
                "ToolSearch",
            ],
        ),
        (
            "codex",
            [
                "${PLUGIN_ROOT}",
                "<directory containing this SKILL.md>",
                ".codex-plugin/plugin.json",
                "gpt-6.2-sol",
                "wait for each subagent to finish",
                "send_input",
                "Messaging capability: available",
                "tool search",
            ],
        ),
    ] {
        let result = weaft(&root, "preview")
            .args(["--target", host])
            .assert()
            .success();
        let content = String::from_utf8_lossy(&result.get_output().stdout);
        assert!(content.contains("Package: plugins/workflow."), "{content}");
        for term in terms {
            assert!(
                content.contains(term),
                "{host} did not render {term}: {content}"
            );
        }
    }
}

#[test]
fn unsupported_runtime_forms_and_invalid_tier_selections_fail_closed() {
    for (invocation, error) in [
        (
            r#"model(tier="advanced")"#,
            r#"cursor: no model mapping for tier "advanced""#,
        ),
        (
            r#"model("reviewer", tier="advanced")"#,
            "cursor: model requires either a role or tier",
        ),
        (
            r#"tool("invented", fallback="not a tool")"#,
            r#"unknown operation "invented" for cursor"#,
        ),
        (
            r#"tool("send_message")"#,
            r#"cursor: unavailable tool "send_message""#,
        ),
        (
            r#"plugin_root(scope="unverified")"#,
            "cursor: unknown unverified location for plugin_root",
        ),
        (
            r#"launch_mode("unverified")"#,
            "cursor: unknown launch mode unverified",
        ),
    ] {
        let root = project(
            "cursor",
            &format!(
                "{{% from \"weaft/ops.j2\" import model, tool, plugin_root, launch_mode %}}\n{{{{ {invocation} }}}}"
            ),
        );
        let log = render_error(&root, &["preview"]);
        assert!(
            log.contains(&format!("invalid operation: {error}")),
            "{invocation}: {log}"
        );
    }
}
