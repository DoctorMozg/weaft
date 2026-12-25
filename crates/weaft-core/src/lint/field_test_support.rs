//! Projects and findings for the field rules.

use super::{Diagnostic, Project, run};
use crate::ir::{Artifact, ArtifactMeta, ProjectInfo, Targets};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLC003, WLC004, WLC005};

/// A file-backed artifact with only the structural frontmatter set.
pub(super) fn artifact(
    kind: ArtifactKind,
    name: &str,
    body: &str,
    targets: Targets,
    source_path: PathBuf,
) -> Artifact {
    Artifact {
        kind,
        frontmatter: ArtifactMeta {
            name: name.into(),
            description: "d".into(),
            targets,
            kind_override: None,
            when: None,
            fields: BTreeMap::new(),
        },
        body: body.into(),
        source_path,
    }
}

/// Keep authored values and positions intact, including an absent tools field.
pub(super) fn project(kind: ArtifactKind, fields: &str, hosts: &[&str]) -> Project {
    let frontmatter =
        yaml_serde::from_str(&format!("name: example\ndescription: Demo.\n{fields}\n"))
            .expect("valid fixture frontmatter");
    let root = std::env::temp_dir().join(format!("weaft-field-lint-{}", std::process::id()));
    Project {
        info: ProjectInfo {
            targets: Targets {
                supported: hosts.iter().map(ToString::to_string).collect(),
                ..Default::default()
            },
            ..yaml_serde::from_str("name: demo\nversion: '0.1.0'\n")
                .expect("valid fixture manifest")
        },
        artifacts: vec![Artifact {
            kind,
            frontmatter,
            body: "Demo body.".to_owned(),
            source_path: root.join("example.md"),
        }],
        root,
        collection: None,
        warnings: Vec::new(),
    }
}

/// Keep unrelated pass results out of the field-rule assertions.
pub(super) fn findings(project: &Project, strict: bool) -> Vec<Diagnostic> {
    run(project, strict, &|_| true)
        .into_iter()
        .filter(|finding| [&WLC003, &WLC004, &WLC005].contains(&finding.rule()))
        .collect()
}
