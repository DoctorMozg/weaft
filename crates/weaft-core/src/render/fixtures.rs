//! Fixtures shared by the render tests.

use crate::ir::{Artifact, ArtifactMeta, ProjectInfo, Targets};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

pub(crate) fn fixture(
    kind: ArtifactKind,
    name: &str,
    body: &str,
    source_path: impl Into<PathBuf>,
) -> Artifact {
    Artifact {
        kind,
        frontmatter: ArtifactMeta {
            name: name.into(),
            description: "d".into(),
            targets: Targets::default(),
            kind_override: None,
            when: None,
            fields: BTreeMap::new(),
        },
        body: body.into(),
        source_path: source_path.into(),
    }
}

pub(crate) fn skill(body: &str) -> Artifact {
    fixture(ArtifactKind::Skill, "demo", body, "demo.md")
}

pub(crate) fn project() -> ProjectInfo {
    ProjectInfo {
        name: "proj".into(),
        version: "0.1.0".into(),
        description: String::new(),
        meta: Default::default(),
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
    }
}
