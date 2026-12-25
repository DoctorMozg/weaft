//! A Codex project launches its own subagents by role name.

use super::dispatch_fixtures::{LaunchRoute, assert_codex_dispatch};
use super::fixtures::{defaults, describe_dispatch_error, find_artifact, newline_fixture};
use crate::render;
use crate::render::RoleLookup;
use crate::test_support::Tree;
use weaft_hosts::capability::CODEX;
use weaft_hosts::kind::ArtifactKind;

#[test]
fn project_codex_dispatch_uses_native_role_and_signed_spawn_controls() {
    let (_scratch, project) = newline_fixture(
        "{{ dispatch('reviewer') }}\n",
        &[(
            "agents/reviewer.md",
            "---\nname: reviewer\ndescription: Test role.\n---\nReview the change.\n",
        )],
    );
    let unit = project.units()[0];
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
    let ctx = lookup.ctx();
    let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");
    let rendered = render::render_scoped(skill, &ctx).unwrap();
    assert_codex_dispatch(&rendered, LaunchRoute::Native("reviewer"), None, None);
}

#[test]
fn project_codex_dispatch_preserves_both_effective_native_pins() {
    let (_scratch, project) = newline_fixture(
        "{{ dispatch('reviewer') }}\n",
        &[
            (
                "weaft.yaml",
                "name: native-fixture\nversion: 0.1.0\nparameters: {deep: {type: bool, default: true}}\n",
            ),
            (
                "agents/reviewer.md",
                "---\nname: reviewer\ndescription: Test role.\n\
                     targets: {codex: {model: \"fixture`-native-\\\"model\\\\path\\u0001end\", model_reasoning_effort: low, when: {deep: {model_reasoning_effort: high}}}}\n\
                     ---\nReview the change.\n",
            ),
        ],
    );
    let unit = project.units()[0];
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
    let ctx = lookup.ctx();
    let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");

    let rendered = render::render_scoped(skill, &ctx).unwrap();

    assert_codex_dispatch(
        &rendered,
        LaunchRoute::Native("reviewer"),
        Some("fixture`-native-\"model\\path\u{1}end"),
        Some("high"),
    );
}

#[test]
fn project_codex_lookup_rejects_missing_native_role_with_caller_context() {
    let tree = Tree::new("native-lookup", "targets: {supported: [codex]}\n");
    tree.file(
        "agents/reviewer.md",
        "---\nname: reviewer\ndescription: Test role.\n---\nReview the change.\n",
    );
    tree.file(
        "skills/native-lookup.md",
        "---\nname: project-lookup-caller\ndescription: Dispatch fixture.\n---\n\
             {{ dispatch('reviewer') }}\n",
    );
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
    let ctx = lookup.ctx();
    let mut caller = find_artifact(&project, ArtifactKind::Skill, "project-lookup-caller").clone();

    let rendered = render::render_scoped(&caller, &ctx).unwrap();
    assert_codex_dispatch(&rendered, LaunchRoute::Native("reviewer"), None, None);

    caller.body = "{{ dispatch('unregistered-review-role') }}\n".into();

    let error = render::render_scoped(&caller, &ctx)
        .expect_err("the native role must be declared on the project");
    let message = describe_dispatch_error(&error).replace('\\', "/");
    for detail in [
        "codex",
        "skills/native-lookup.md",
        "project-lookup-caller",
        "unregistered-review-role",
    ] {
        assert!(message.contains(detail), "{message}");
    }
    assert!(
        message.contains(
            "unknown role \"unregistered-review-role\" in this unit or its declared local dependencies"
        ),
        "{message}"
    );
}
