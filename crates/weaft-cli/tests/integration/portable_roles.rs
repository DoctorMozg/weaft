//! Codex package prompts reached through the portable delegate operation.

#![allow(clippy::unwrap_used)]

use crate::support::weaft;
use assert_cmd::Command;

use crate::support::template_imports::flat_stderr;

use std::fs;

use std::path::Path;

use tempfile::{TempDir, tempdir};

use weaft_hosts::sourcemap::SourceMap;

const IMPORT: &str = r#"{% from "weaft/ops.j2" import available, delegate %}"#;

fn write(root: &Path, path: &str, contents: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn fixture(entry: &str, role: &str) -> TempDir {
    let root = tempdir().unwrap();
    let dir = root.path();
    write(
        dir,
        "weaft.yaml",
        "name: portable-roles\nversion: 0.1.0\nplugins_dir: plugins\n\
         targets: {supported: [codex]}\nmarketplace: {name: local, owner: {name: Test}}\n",
    );
    write(
        dir,
        "plugins/alpha/plugin.yaml",
        "description: Entry plugin.\nversion: 1.0.0\nauthor: {name: Test}\ndependencies: [beta]\n",
    );
    write(
        dir,
        "plugins/alpha/skills/entry.md",
        &format!("---\nname: entry\ndescription: Run a review.\n---\n{IMPORT}\n{entry}\n"),
    );
    write(
        dir,
        "plugins/beta/plugin.yaml",
        "parameters: {tone: {type: string, default: formal}}\n",
    );
    write(
        dir,
        "plugins/beta/agents/reviewer.md",
        &format!("---\nname: reviewer\ndescription: Review code.\n---\n{role}\n"),
    );
    root
}

fn build(root: &TempDir) -> Command {
    let mut cli = weaft();
    cli.current_dir(root.path()).args([
        "build", "--target", "codex", "--plugin", "alpha", "--out", "dist",
    ]);
    cli
}

/// Builds `alpha`, expecting exit 1, and returns the whitespace-flattened diagnostics.
fn build_error(root: &TempDir) -> String {
    let output = build(root).assert().code(1).get_output().clone();
    flat_stderr(&output)
}

#[test]
fn filtered_build_copies_the_reached_role_from_its_own_unit_once() {
    let root = fixture(
        r#"{{ delegate("reviewer", "Review the patch") }}
{{ delegate("reviewer", "Check the result") }}"#,
        "Review in {{ params.tone }} style.",
    );
    write(
        root.path(),
        "plugins/beta/agents/unrelated.md",
        "---\nname: unrelated\ndescription: Other role.\n---\n{{ missing_variable }}\n",
    );
    build(&root).assert().success();

    let dist = root.path().join("dist");
    let package = dist.join("codex/plugins/alpha");
    let role = fs::read_to_string(package.join("roles/reviewer.md")).unwrap();
    assert_eq!(role.trim(), "Review in formal style.");
    let skill = fs::read_to_string(package.join("skills/entry/SKILL.md")).unwrap();
    assert!(
        skill.contains("Read the complete role prompt from `roles/reviewer.md` under that root"),
        "{skill}"
    );
    assert!(!skill.contains("plugins/beta/roles/"));
    assert!(!dist.join("codex/plugins/beta").exists());
    assert!(!dist.join("codex/.codex/agents/reviewer.toml").exists());
}

#[test]
fn queries_do_not_copy_roles() {
    let root = fixture(
        r#"{% if available("subagent", "reviewer") %}Role available.{% endif %}"#,
        "{{ missing_variable }}",
    );
    build(&root).assert().success();

    let package = root.path().join("dist/codex/plugins/alpha");
    let skill = fs::read_to_string(package.join("skills/entry/SKILL.md")).unwrap();
    assert!(skill.contains("Role available."), "{skill}");
    assert!(!package.join("roles").exists());
}

#[test]
fn nested_delegation_copies_roles_to_the_original_beneficiary() {
    let root = fixture(
        r#"{{ delegate("reviewer", "Review the patch") }}"#,
        &format!(
            r#"{IMPORT}
{{{{ delegate("grader", "Grade the review") }}}}"#
        ),
    );
    write(
        root.path(),
        "plugins/beta/agents/grader.md",
        "---\nname: grader\ndescription: Grade a review.\n---\nCheck the evidence.\n",
    );

    build(&root).assert().success();
    let roles = root.path().join("dist/codex/plugins/alpha/roles");
    let reviewer = fs::read_to_string(roles.join("reviewer.md")).unwrap();
    assert!(
        reviewer.contains("Read the complete role prompt from `roles/grader.md` under that root"),
        "{reviewer}"
    );
    assert!(roles.join("grader.md").is_file());

    weaft()
        .current_dir(root.path())
        .args(["build", "--target", "codex", "--out", "full"])
        .assert()
        .success();
    let full = root.path().join("full/codex/plugins");
    assert!(full.join("alpha/roles/grader.md").is_file());
    assert!(!full.join("beta").exists());
}

#[test]
fn nested_cycles_fail_with_source_and_beneficiary() {
    let root = fixture(
        r#"{{ delegate("reviewer", "Review the patch") }}"#,
        &format!(
            r#"{IMPORT}
{{{{ delegate("reviewer", "Restart the review") }}}}"#
        ),
    );

    let log = build_error(&root);
    assert!(
        log.contains("role dispatch cycle: beta:reviewer → beta:reviewer"),
        "{log}"
    );
    assert!(
        log.contains("codex dispatch from reviewer (plugins/beta/agents/"),
        "{log}"
    );
    assert!(!root.path().join("dist/codex/plugins/alpha").exists());
}

#[test]
fn ambiguous_dependency_roles_fail_before_publication() {
    let root = fixture(
        r#"{{ delegate("reviewer", "Review the patch") }}"#,
        "Review for beta.",
    );
    write(
        root.path(),
        "plugins/alpha/plugin.yaml",
        "description: Entry plugin.\nversion: 1.0.0\nauthor: {name: Test}\ndependencies: [beta, gamma]\n",
    );
    write(
        root.path(),
        "plugins/gamma/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Review the patch.\n---\nReview for gamma.\n",
    );

    let log = build_error(&root);
    assert!(
        log.contains(
            "invalid operation: ambiguous role \"reviewer\": beta:reviewer, gamma:reviewer"
        ),
        "{log}"
    );
    assert!(!root.path().join("dist/codex/plugins/alpha").exists());
}

#[test]
fn sourcemap_links_the_package_copy_to_its_source_role() {
    let root = fixture(
        r#"{{ delegate("reviewer", "Review the patch") }}"#,
        "Review in {{ params.tone }} style.",
    );
    weaft()
        .current_dir(root.path())
        .args(["build", "--target", "codex", "--sourcemap", "--out", "dist"])
        .assert()
        .success();

    let sourcemap =
        fs::read_to_string(root.path().join("dist/.weaft/codex.sourcemap.json")).unwrap();
    let map = SourceMap::from_json(&sourcemap).unwrap();
    let emitted = map
        .files
        .iter()
        .find(|entry| entry.path == "plugins/alpha/roles/reviewer.md")
        .unwrap();
    assert_eq!(
        emitted.sources[0].source_path,
        "plugins/beta/agents/reviewer.md"
    );
}

#[test]
fn two_sources_cannot_claim_the_same_beneficiary_path() {
    let root = fixture(
        r#"{{ delegate("grader", "Grade the patch") }}
{{ delegate("reviewer", "Review the patch") }}"#,
        &format!(
            r#"{IMPORT}
{{{{ delegate("grader", "Grade the review") }}}}"#
        ),
    );
    for plugin in ["alpha", "beta"] {
        write(
            root.path(),
            &format!("plugins/{plugin}/agents/grader.md"),
            "---\nname: grader\ndescription: Grade a review.\n---\nCheck the evidence.\n",
        );
    }

    let log = build_error(&root);
    assert!(
        log.contains(
            "error[WLP015 duplicate]: `plugins/alpha/agents/grader.md` and \
             `plugins/beta/agents/grader.md` both write `plugins/alpha/roles/grader.md` \
             for beneficiary `alpha` on `codex`"
        ),
        "{log}"
    );
    assert!(!root.path().join("dist/codex/plugins/alpha").exists());
}

#[test]
fn dispatch_and_delegate_share_one_dependency_prompt_and_profile() {
    let root = fixture(
        r#"{{ dispatch("beta:reviewer") }}
{{ delegate("beta:reviewer", "Review the patch") }}"#,
        "Inspect.",
    );
    let manifest = root.path().join("weaft.yaml");
    fs::write(&manifest, fs::read_to_string(&manifest).unwrap() +
        "model_profiles:\n  advanced:\n    codex: {model: review-pin, reasoning_effort: high}\n").unwrap();
    write(
        root.path(),
        "plugins/beta/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Review code.\nmodel_tier: advanced\n---\nInspect.",
    );
    build(&root).assert().success();
    let package = root.path().join("dist/codex/plugins/alpha");
    let skill = fs::read_to_string(package.join("skills/entry/SKILL.md")).unwrap();
    assert_eq!(
        skill.matches(r#""model": "review-pin""#).count(),
        4,
        "{skill}"
    );
    assert_eq!(
        skill.matches(r#""reasoning_effort": "high""#).count(),
        4,
        "{skill}"
    );
    assert_eq!(fs::read_dir(package.join("roles")).unwrap().count(), 1);
}
