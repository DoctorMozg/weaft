use super::{check, rules};
use crate::ir::{Artifact, ArtifactMeta, Meta, Project, ProjectInfo, Targets};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

fn named(kind: ArtifactKind, name: &str) -> Artifact {
    Artifact {
        kind,
        frontmatter: ArtifactMeta {
            name: name.into(),
            description: "d".into(),
            targets: Targets::default(),
            when: None,
            kind_override: None,
            fields: BTreeMap::new(),
        },
        body: "body".into(),
        source_path: PathBuf::from(format!("{}/{name}.md", kind.as_str())),
    }
}

fn project(artifacts: Vec<Artifact>) -> Project {
    Project {
        info: ProjectInfo {
            name: "p".into(),
            version: "0.1.0".into(),
            description: String::new(),
            meta: Meta::default(),
            targets: Targets::default(),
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
fn two_skills_with_same_name_is_an_error() {
    let p = project(vec![
        named(ArtifactKind::Skill, "greet"),
        named(ArtifactKind::Skill, "greet"),
    ]);
    let diags = check(&p);

    assert!(
        diags
            .iter()
            .any(|d| d.rule() == &rules::WLX001 && d.message.contains("greet")),
        "two skills with the same name must produce a WLX001 error; got: {diags:?}",
    );
}

#[test]
fn same_name_different_kinds_is_not_a_duplicate() {
    // A skill and a subagent may share a name — they occupy different kind namespaces.
    let p = project(vec![
        named(ArtifactKind::Skill, "greet"),
        named(ArtifactKind::Subagent, "greet"),
    ]);
    let diags = check(&p);

    assert!(
        diags.iter().all(|d| d.rule() != &rules::WLX001),
        "a skill and a subagent sharing a name must not be flagged as duplicate; got: {diags:?}",
    );
}

#[test]
fn unique_names_produce_no_duplicate_error() {
    let p = project(vec![
        named(ArtifactKind::Skill, "greet"),
        named(ArtifactKind::Skill, "farewell"),
    ]);
    let diags = check(&p);

    assert!(
        diags.iter().all(|d| d.rule() != &rules::WLX001),
        "skills with distinct names must not produce a WLX001 error; got: {diags:?}",
    );
}
