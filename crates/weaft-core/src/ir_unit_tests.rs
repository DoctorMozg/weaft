use super::*;
use crate::test_support::collection_project;
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;

fn artifact(kind: ArtifactKind, name: &str) -> Artifact {
    Artifact {
        kind,
        frontmatter: yaml_serde::from_str(&format!("name: {name}\ndescription: d\n")).unwrap(),
        body: String::new(),
        source_path: PathBuf::from(format!("{name}.md")),
    }
}

#[test]
fn units_flat_is_one_unit() {
    let project = Project {
        info: yaml_serde::from_str("name: flat\nversion: 0.1.0\n").unwrap(),
        artifacts: vec![
            artifact(ArtifactKind::Skill, "s"),
            artifact(ArtifactKind::Subagent, "a"),
        ],
        root: PathBuf::from("/tmp/flat"),
        collection: None,
        warnings: Vec::new(),
    };
    assert!(!project.is_collection());
    let units = project.units();
    assert_eq!(units.len(), 1);
    let unit = units[0];
    assert!(unit.plugin.is_none() && unit.plugin_name().is_none());
    assert_eq!(unit.source_dir(), Path::new("/tmp/flat"));
    assert_eq!(unit.info().name, "flat");
    assert_eq!(unit.artifacts().len(), 2);
    assert_eq!(unit.skills().count(), 1);
    assert_eq!(unit.agents().count(), 1);
}

#[test]
fn units_collection_is_project_plus_plugins_sorted() {
    let root = Path::new("/tmp/coll");
    let project = collection_project(
        root,
        &[
            ("beta", vec![artifact(ArtifactKind::Subagent, "b")]),
            ("alpha", vec![artifact(ArtifactKind::Skill, "a")]),
        ],
    );
    assert!(project.is_collection());
    let units = project.units();
    let names: Vec<Option<&str>> = units.iter().map(|u| u.plugin_name()).collect();
    assert_eq!(names, [None, Some("alpha"), Some("beta")]);
    assert_eq!(units[0].source_dir(), root);
    assert_eq!(units[1].source_dir(), root.join("plugins/alpha"));
    assert_eq!(units[1].skills().count(), 1);
    assert_eq!(units[1].agents().count(), 0);
    assert_eq!(units[2].agents().count(), 1);
    assert!(units[0].artifacts().is_empty());
}

#[test]
fn implicit_plugin_name_prefers_plugin_block() {
    let mut project = Project {
        info: yaml_serde::from_str("name: fx\nversion: 0.1.0\n").unwrap(),
        artifacts: Vec::new(),
        root: PathBuf::from("/tmp/n"),
        collection: None,
        warnings: Vec::new(),
    };
    assert_eq!(project.implicit_plugin_name(), "fx");
    project.info.plugin = Some(yaml_serde::from_str("name: x\n").unwrap());
    assert_eq!(project.implicit_plugin_name(), "x");
}

#[test]
fn invalid_targets_pi_is_rejected_with_a_specific_message() {
    let cases = [
        (
            "unknown option",
            "pi:\n    agents: x",
            "targets: unknown targets.pi option String(\"agents\") at line 4 column 3",
        ),
        (
            "not a map",
            "pi: yes",
            "targets: targets.pi expects a map with an optional subagents profile at line 4 column 3",
        ),
        (
            "wrong profile",
            "pi:\n    subagents: v1",
            "targets: targets.pi.subagents expects `pi-subagents-0.90.0`, got String(\"v1\") at line 4 column 3",
        ),
    ];
    for (case, block, message) in cases {
        let src = format!("name: p\nversion: 0.1.0\ntargets:\n  {block}\n");
        let err = yaml_serde::from_str::<ProjectInfo>(&src).expect_err(case);
        assert_eq!(err.to_string(), message, "{case}");
    }
}

#[test]
fn valid_targets_pi_lands_in_overrides() {
    let src = "name: p\nversion: 0.1.0\ntargets:\n  pi:\n    subagents: pi-subagents-0.90.0\n";
    let info: ProjectInfo = yaml_serde::from_str(src).unwrap();
    let pi = info.targets.overrides.get("pi").expect("pi override");
    assert_eq!(
        pi.get("subagents").and_then(yaml_serde::Value::as_str),
        Some("pi-subagents-0.90.0")
    );
}
