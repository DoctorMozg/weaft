use super::*;
use crate::ir::{Artifact, Meta, Project, ProjectInfo, Targets};
use crate::lint::field_test_support::artifact;
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

fn targets_list(supported: &[&str]) -> Targets {
    Targets {
        supported: supported.iter().map(ToString::to_string).collect(),
        overrides: BTreeMap::new(),
    }
}

fn skill_artifact(name: &str, supported: &[&str]) -> Artifact {
    artifact(
        ArtifactKind::Skill,
        name,
        "body",
        targets_list(supported),
        PathBuf::from(format!("skills/{name}.md")),
    )
}

fn project_for(artifacts: Vec<Artifact>, project_supported: &[&str]) -> Project {
    Project {
        info: ProjectInfo {
            name: "p".into(),
            version: "0".into(),
            description: String::new(),
            meta: Meta::default(),
            targets: targets_list(project_supported),
            parameters: BTreeMap::new(),
            model_profiles: BTreeMap::new(),
            template_imports: Vec::new(),
            shared_resources: Vec::new(),
            settings: None,
            mcp_servers: BTreeMap::new(),
            ignore: Vec::new(),
            plugin: None,
            lint: None,
            plugins_dir: None,
            marketplace: None,
        },
        artifacts,
        root: PathBuf::from("/weaft-nonexistent-root"),
        collection: None,
        warnings: Vec::new(),
    }
}

#[test]
fn disjoint_artifact_and_project_targets_warns() {
    // Artifact targets `cursor` but the project only targets `claude-code` — the artifact
    // will never be compiled. This must produce a WLC002 warning.
    let p = project_for(vec![skill_artifact("greet", &["cursor"])], &["claude-code"]);
    let diags = check(&p);

    let warns: Vec<_> = diags
        .iter()
        .filter(|d| d.rule() == &rules::WLC002)
        .collect();
    assert_eq!(
        warns.len(),
        1,
        "one empty-intersection warning for the disjoint artifact; got: {diags:?}",
    );
    assert!(
        warns[0].message.contains("greet"),
        "the warning must name the artifact; got: {:?}",
        warns[0].message,
    );
}

#[test]
fn overlapping_targets_produce_no_warning() {
    let p = project_for(
        vec![skill_artifact("greet", &["claude-code"])],
        &["claude-code"],
    );
    let diags = check(&p);

    assert!(
        diags.iter().all(|d| d.rule() != &rules::WLC002),
        "an artifact that overlaps the project hosts must not warn; got: {diags:?}",
    );
}

#[test]
fn artifact_with_empty_supported_list_does_not_warn() {
    // An empty `supported` list means "all project hosts" — never an empty intersection.
    let p = project_for(vec![skill_artifact("greet", &[])], &["claude-code"]);
    let diags = check(&p);

    assert!(
        diags.iter().all(|d| d.rule() != &rules::WLC002),
        "an artifact with an empty `supported` list must not warn; got: {diags:?}",
    );
}
