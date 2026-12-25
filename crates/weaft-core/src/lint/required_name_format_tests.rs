use super::{check, is_valid_name, rules};
use crate::ir::{Artifact, ArtifactMeta, Meta, Project, ProjectInfo, Targets};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

fn skill_named(name: &str) -> Artifact {
    Artifact {
        kind: ArtifactKind::Skill,
        frontmatter: ArtifactMeta {
            name: name.into(),
            description: "d".into(),
            targets: Targets::default(),
            when: None,
            kind_override: None,
            fields: BTreeMap::new(),
        },
        body: "body".into(),
        source_path: PathBuf::from(format!("skills/{name}.md")),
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
fn valid_slug_names_pass() {
    for name in [
        "a",
        "z9",
        "my-skill",
        "safe_deleter",
        "foo.bar",
        "code-review-v2",
    ] {
        assert!(is_valid_name(name), "`{name}` should be a valid slug");
    }
}

#[test]
fn invalid_slug_names_fail() {
    for name in [
        "My-Skill", // uppercase
        "my skill", // space
        "../evil",  // path traversal
        "-start",   // starts with dash
        ".start",   // starts with dot
        "",         // empty
        "UPPER",    // uppercase
        "a/b",      // slash
    ] {
        assert!(!is_valid_name(name), "`{name}` should fail slug validation");
    }
}

#[test]
fn skill_with_uppercase_name_produces_invalid_name_error() {
    let p = project(vec![skill_named("MySkill")]);
    let diags = check(&p);

    assert!(
        diags
            .iter()
            .any(|d| d.rule() == &rules::WLS002 && d.message.contains("MySkill")),
        "a skill with an uppercase name must produce WLS002 error; got: {diags:?}",
    );
}

#[test]
fn skill_with_valid_name_produces_no_name_format_error() {
    let p = project(vec![skill_named("my-skill")]);
    let diags = check(&p);

    assert!(
        diags.iter().all(|d| d.rule() != &rules::WLS002),
        "a skill with a valid slug must not produce WLS002 error; got: {diags:?}",
    );
}

#[test]
fn lint_same_name_in_two_plugins_is_not_duplicate() {
    use crate::test_support::{collection_project, prose};
    let skill = || prose(ArtifactKind::Skill, "dup", "", "Body.");
    let project = collection_project(
        std::path::Path::new("/tmp/req-two"),
        &[("alpha", vec![skill()]), ("beta", vec![skill()])],
    );
    assert!(check(&project).iter().all(|d| d.rule() != &rules::WLX001));
}

#[test]
fn lint_same_name_twice_in_one_plugin_is_duplicate_tagged() {
    use crate::test_support::{collection_project, prose};
    let skill = || prose(ArtifactKind::Skill, "dup", "", "Body.");
    let project = collection_project(
        std::path::Path::new("/tmp/req-one"),
        &[("alpha", vec![skill(), skill()]), ("beta", vec![])],
    );
    let dups: Vec<_> = check(&project)
        .into_iter()
        .filter(|d| d.rule() == &rules::WLX001)
        .collect();
    assert_eq!(dups.len(), 1);
    assert_eq!(dups[0].plugin.as_deref(), Some("alpha"));
}
