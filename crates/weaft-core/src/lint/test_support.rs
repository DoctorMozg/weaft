//! Projects and findings for the field rules.

use crate::diag::Diagnostic;
use crate::ir::{Artifact, ArtifactMeta, Project, ProjectInfo, Targets};
use crate::lint::run;
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::kind::ArtifactKind::Subagent;
use weaft_hosts::rules::{Rule, WLC003, WLC004, WLC005};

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

pub(super) const AGENT_HOSTS: &[&str] = &["claude-code", "cursor", "opencode", "codex"];

pub(super) fn subagent_findings(fields: &str, hosts: &[&str]) -> Vec<Diagnostic> {
    findings(&project(Subagent, fields, hosts), false)
}

pub(super) fn assert_finding(finding: &Diagnostic, rule: &Rule, terms: &[&str]) {
    assert_eq!(finding.rule(), rule, "{finding:?}");
    for term in terms {
        assert!(
            finding.message.contains(term),
            "missing {term:?}: {finding:?}"
        );
    }
}
