use std::path::PathBuf;
use weaft_core::ir::{Artifact, ProjectInfo};
use weaft_core::pipeline::overrides;
use weaft_core::pipeline::resolve::Scope;
use weaft_core::{params, profiles};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::capability::{ANTIGRAVITY, CLAUDE_CODE, CODEX};
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::Value;

const MAPPINGS: &str = "
model_profiles:
  standard:
    codex: {model: project-pin, reasoning_effort: medium}
    antigravity: {model: flash}
  flagship:
    claude-code: {model: fable}
";

fn project(yaml: &str) -> ProjectInfo {
    yaml_serde::from_str(&format!("name: example\nversion: 1\n{yaml}")).unwrap()
}

fn role(fields: &str) -> Artifact {
    Artifact {
        kind: ArtifactKind::Subagent,
        frontmatter: yaml_serde::from_str(&format!(
            "name: reviewer\ndescription: Review\n{fields}"
        ))
        .unwrap(),
        source_path: PathBuf::from("agents/reviewer.md"),
        body: String::new(),
    }
}

fn resolve(
    artifact: &Artifact,
    info: &ProjectInfo,
    host: &HostCapabilities,
) -> Result<Option<profiles::Profile>, String> {
    let view = selected(artifact, info, host);
    profiles::resolve(artifact, info, host, &view)
}

fn selected(
    artifact: &Artifact,
    info: &ProjectInfo,
    host: &HostCapabilities,
) -> overrides::OverrideView {
    let values = params::resolve(&info.parameters, &[]).unwrap();
    overrides::select(artifact, host.id, &info.parameters, &values).unwrap()
}

#[test]
fn overrides_model_and_effort_independently() {
    let role =
        role("model_tier: standard\nreasoning_effort: high\ntargets:\n  codex: {model: role-pin}");
    let profile = resolve(&role, &project(MAPPINGS), &CODEX).unwrap().unwrap();
    assert_eq!(profile.tier, "standard");
    assert_eq!(profile.model.as_deref(), Some("role-pin"));
    assert_eq!(profile.effort.as_deref(), Some("high"));

    let mut fields = vec![("model".into(), Value::String("old".into()))];
    profile.apply(&mut fields, &CODEX);
    assert_eq!(
        fields,
        [
            ("model".into(), Value::String("role-pin".into())),
            (
                "model_reasoning_effort".into(),
                Value::String("high".into())
            ),
        ],
    );
}

#[test]
fn preserves_legacy_roles_and_requires_an_explicit_flagship_tier() {
    let project = project(MAPPINGS);
    let legacy = role("model: fable");
    assert!(resolve(&legacy, &project, &CLAUDE_CODE).unwrap().is_none());
    let profile = resolve(&role("model_tier: flagship"), &project, &CLAUDE_CODE)
        .unwrap()
        .unwrap();
    assert_eq!(profile.model.as_deref(), Some("fable"));
    let error = resolve(
        &role("model_tier: light\nmodel: fable"),
        &project,
        &CLAUDE_CODE,
    )
    .unwrap_err();
    assert!(error.contains("flagship"), "{error}");
}

#[test]
fn role_references_report_the_pin_emitted_by_legacy_mapping() {
    let role = role("model: sonnet");
    let project = project(MAPPINGS);
    let claude = profiles::for_reference(
        &role,
        &project,
        &CLAUDE_CODE,
        Scope::Project,
        &selected(&role, &project, &CLAUDE_CODE),
    )
    .unwrap();
    assert_eq!(claude.model.as_deref(), Some("sonnet"));
    assert_eq!(claude.tier, "native");

    let codex = profiles::for_reference(
        &role,
        &project,
        &CODEX,
        Scope::Project,
        &selected(&role, &project, &CODEX),
    )
    .unwrap();
    assert!(codex.model.is_none());
    assert_eq!(codex.tier, "inherit");
}

#[test]
fn reports_missing_mapping_unrepresentable_effort_and_inherited_pin() {
    let project = project(MAPPINGS);
    for (source, host, detail) in [
        ("model_tier: light", &CODEX, "no model mapping"),
        (
            "model_tier: standard\nreasoning_effort: high",
            &ANTIGRAVITY,
            "reasoning effort",
        ),
        (
            "model_tier: inherit\ntargets:\n  codex: {model: pinned}",
            &CODEX,
            "inherit",
        ),
    ] {
        let error = resolve(&role(source), &project, host).unwrap_err();
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn effort_alone_leaves_model_unpinned() {
    let profile = resolve(
        &role("reasoning_effort: high\nmodel: sonnet"),
        &project(MAPPINGS),
        &CODEX,
    )
    .unwrap()
    .unwrap();
    assert!(profile.model.is_none());
    assert_eq!(profile.effort.as_deref(), Some("high"));
}

#[test]
fn project_supplies_both_model_and_effort_when_the_role_only_selects_a_tier() {
    let project = project(MAPPINGS);
    let role = role("model_tier: standard");

    let codex = resolve(&role, &project, &CODEX).unwrap().unwrap();
    assert_eq!(codex.model.as_deref(), Some("project-pin"));
    assert_eq!(codex.effort.as_deref(), Some("medium"));

    let antigravity = resolve(&role, &project, &ANTIGRAVITY).unwrap().unwrap();
    assert_eq!(antigravity.model.as_deref(), Some("flash"));
    assert!(antigravity.effort.is_none());
}

#[test]
fn native_effort_overrides_the_role_without_replacing_the_project_model() {
    let role = role(
        "model_tier: standard\nreasoning_effort: high\ntargets:\n  codex: {model_reasoning_effort: low}",
    );
    let profile = resolve(&role, &project(MAPPINGS), &CODEX).unwrap().unwrap();
    assert_eq!(profile.model.as_deref(), Some("project-pin"));
    assert_eq!(profile.effort.as_deref(), Some("low"));
}

#[test]
fn resolves_conditional_native_model_and_effort_for_the_same_profile() {
    let project = project(&format!(
        "{MAPPINGS}\nparameters:\n  fast: {{type: bool, default: false}}"
    ));
    let role = role(
        "model_tier: standard\ntargets:\n  codex:\n    model: direct-pin\n    when:\n      fast: {model: selected-pin, model_reasoning_effort: low}",
    );
    let profile = resolve(&role, &project, &CODEX).unwrap().unwrap();
    assert_eq!(profile.model.as_deref(), Some("direct-pin"));
    assert_eq!(profile.effort.as_deref(), Some("medium"));

    let params = params::resolve(&project.parameters, &[("fast".into(), "true".into())]).unwrap();
    let view = overrides::select(&role, CODEX.id, &project.parameters, &params).unwrap();
    let profile = profiles::resolve(&role, &project, &CODEX, &view)
        .unwrap()
        .unwrap();
    assert_eq!(profile.model.as_deref(), Some("selected-pin"));
    assert_eq!(profile.effort.as_deref(), Some("low"));
}

#[test]
fn portable_effort_obeys_the_codex_admission_table() {
    for effort in ["none", "minimal", "max"] {
        let role = role(&format!("reasoning_effort: {effort}"));
        let error = resolve(&role, &project(MAPPINGS), &CODEX).unwrap_err();
        assert!(error.contains(effort), "{error}");
    }
}

#[test]
fn a_copied_host_without_its_own_dated_table_rejects_every_value() {
    let codex = HostCapabilities {
        id: "custom",
        ..CODEX
    };
    let antigravity = HostCapabilities {
        id: "custom",
        ..ANTIGRAVITY
    };
    for (host, source, detail) in [
        (&codex, "reasoning_effort: low", "reasoning effort `low`"),
        (
            &antigravity,
            "model_tier: standard\nmodel: pro",
            "model `pro`",
        ),
    ] {
        let error = resolve(&role(source), &project(""), host).unwrap_err();
        assert!(error.contains(detail), "{error}");
    }
}
