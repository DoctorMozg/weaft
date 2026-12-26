use crate::ir::{Artifact, ArtifactMeta, Parameter};
use crate::params::{ParamValue, ParamValues};
use crate::pipeline::guards::{GuardCheckInput, check_guards};
use crate::pipeline::overrides::{OverrideView, select, select_claude_activation_candidates};
use crate::pipeline::resolve::{Scope, resolve};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use weaft_hosts::capability::{CLAUDE_CODE, CURSOR, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC019;

fn artifact(kind: ArtifactKind, yaml: &str) -> Artifact {
    let fm: ArtifactMeta = yaml_serde::from_str(yaml).expect("valid fixture yaml");
    Artifact {
        kind,
        frontmatter: fm,
        body: "Body.\n".to_owned(),
        source_path: PathBuf::from(format!("root/{}/a.md", kind.as_str())),
    }
}

fn bool_params(names: &[&str]) -> BTreeMap<String, Parameter> {
    names
        .iter()
        .map(|&name| {
            (
                name.to_owned(),
                Parameter::Bool {
                    default: Some(false),
                    description: None,
                },
            )
        })
        .collect()
}

fn run_check(
    art: &Artifact,
    host: &'static HostCapabilities,
    declared: &BTreeMap<String, Parameter>,
    params: &ParamValues,
) -> Vec<String> {
    let resolved = resolve(art, host, Scope::Project);
    let view = select(art, host.id, declared, params).unwrap_or_else(|_| OverrideView::empty());
    let activation = select_claude_activation_candidates(art, declared, params, &BTreeSet::new());
    check_guards(&GuardCheckInput {
        resolved: &resolved,
        host,
        artifact: art,
        view: &view,
        claude_activation: &activation,
        root: Path::new("root"),
    })
    .into_iter()
    .map(|d| {
        assert_eq!(d.rule(), &WLC019);
        d.message
    })
    .collect()
}

#[test]
fn direct_quoted_boolean_in_claude_override_reports_invalid_on_cursor() {
    let art = artifact(
        ArtifactKind::Skill,
        "name: manual\ndescription: d\ntargets:\n  claude-code: {disable_model_invocation: \"true\"}\n",
    );
    let msgs = run_check(&art, &CURSOR, &BTreeMap::new(), &ParamValues::new());
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("`targets.claude-code.disable_model_invocation`"));
    assert!(msgs[0].to_lowercase().contains("invalid"));
}

#[test]
fn invalid_and_known_false_selectors_distinguish_guarded_from_inactive() {
    let mut declared = bool_params(&["live"]);
    declared.insert(
        "tone".to_owned(),
        Parameter::String {
            default: Some("calm".to_owned()),
            description: None,
        },
    );
    let false_branch = artifact(
        ArtifactKind::Skill,
        "name: manual\ndescription: d\ntargets:\n  claude-code: {when: {live: {disable_model_invocation: true}, other: []}}\n",
    );
    let mut params = ParamValues::new();
    params.insert("live".to_owned(), ParamValue::Bool(false));
    assert!(run_check(&false_branch, &CURSOR, &declared, &params).is_empty());

    let undeclared = artifact(
        ArtifactKind::Skill,
        "name: manual\ndescription: d\ntargets:\n  claude-code: {when: {ghost: {disable_model_invocation: true}}}\n",
    );
    let msgs = run_check(&undeclared, &CURSOR, &declared, &params);
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("`targets.claude-code.when.ghost.disable_model_invocation`"));

    let non_bool = artifact(
        ArtifactKind::Skill,
        "name: manual\ndescription: d\ntargets:\n  claude-code: {when: {tone: {disable_model_invocation: true}}}\n",
    );
    let msgs = run_check(&non_bool, &CURSOR, &declared, &params);
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("`targets.claude-code.when.tone.disable_model_invocation`"));
}

#[test]
fn explicit_portable_activation_takes_precedence_over_claude_fallback() {
    let art = artifact(
        ArtifactKind::Skill,
        "name: manual\ndescription: d\ndisable-model-invocation: false\ntargets:\n  claude-code: {disable_model_invocation: true}\n",
    );
    assert!(run_check(&art, &CURSOR, &BTreeMap::new(), &ParamValues::new()).is_empty());
    assert!(run_check(&art, &CLAUDE_CODE, &BTreeMap::new(), &ParamValues::new()).is_empty());
}

#[test]
fn readonly_with_effective_denial_clears_claude_guard_loss() {
    let partial = artifact(
        ArtifactKind::Subagent,
        "name: rev\ndescription: d\nreadonly: true\ntools: [Read, Bash]\n",
    );
    let msgs = run_check(
        &partial,
        &CLAUDE_CODE,
        &BTreeMap::new(),
        &ParamValues::new(),
    );
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("`readonly`"));

    let complete = artifact(
        ArtifactKind::Subagent,
        "name: rev\ndescription: d\nreadonly: true\ntools: [Read, Bash]\ndisallowedTools: [Bash]\n",
    );
    assert!(
        run_check(
            &complete,
            &CLAUDE_CODE,
            &BTreeMap::new(),
            &ParamValues::new()
        )
        .is_empty()
    );
}
