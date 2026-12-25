//! Kind-aware required-field lint: `check` requires non-empty `name`/`description` on **prose**
//! kinds (skills/subagents/…) and skips config singletons (C-OPEN-QUESTIONS). A `Settings`
//! singleton legitimately has an empty description, so it must NOT be flagged, while an
//! empty-description skill is still a hard error. Both are asserted on the SAME project.

use super::{check, rules};
use crate::ir::{Artifact, ArtifactMeta, Meta, Project, ProjectInfo, Targets};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

/// A file-backed prose artifact of `kind` with the supplied name/description (either may be
/// empty to exercise the required-field rule).
fn prose(kind: ArtifactKind, name: &str, description: &str) -> Artifact {
    Artifact {
        kind,
        frontmatter: ArtifactMeta {
            name: name.into(),
            description: description.into(),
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

/// Required-field errors that concern the named artifact.
fn required_errors_for<'a>(diags: &'a [crate::diag::Diagnostic], name: &str) -> Vec<&'a str> {
    diags
        .iter()
        .filter(|d| d.rule() == &rules::WLS001 && d.is_error())
        .filter(|d| {
            d.artifact.as_ref().is_some_and(|a| a.name == name)
                || d.location
                    .as_deref()
                    .is_some_and(|path| path.contains(name))
                || d.message.contains(name)
        })
        .map(|d| d.message.as_str())
        .collect()
}

#[test]
fn empty_skill_description_is_flagged_but_a_settings_singleton_is_exempt() {
    // Kind-aware required-field lint on one mixed project:
    //   - the Skill with an empty description IS a hard error (regression-preserving);
    //   - the Settings singleton with an empty description is NOT flagged (permissive config).
    let settings =
        Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
    let p = project(vec![prose(ArtifactKind::Skill, "greet", ""), settings]);
    let diags = check(&p);

    assert!(
        !required_errors_for(&diags, "greet").is_empty(),
        "an empty skill description must be a hard required-field error; got: {diags:?}",
    );
    assert!(
        required_errors_for(&diags, "settings").is_empty(),
        "a config singleton with an empty description must be exempt from the required-field \
         lint (permissive per-kind validity); got: {diags:?}",
    );
}

#[test]
fn a_settings_singleton_alone_produces_no_required_field_error() {
    // Isolation: a project whose only non-skill artifact is a Settings singleton (empty name
    // is the from_singleton-supplied name; empty description) must yield zero required-field
    // errors — the singleton is config, not prose. A naive check that requires fields on every
    // artifact would flag the singleton's empty description and fail this.
    let settings =
        Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
    let p = project(vec![settings]);
    let diags = check(&p);

    assert!(
        diags.iter().all(|d| d.rule() != &rules::WLS001),
        "a lone config singleton must not trip the required-field lint; got: {diags:?}",
    );
}
