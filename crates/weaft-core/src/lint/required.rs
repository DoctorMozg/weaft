//! Required-field lint: the project and every *prose* artifact must carry non-empty identifying
//! metadata. Hard errors.
//!
//! The lint iterates the generic `project.artifacts` and is **kind-aware**: prose kinds
//! (instructions / skills / subagents / commands / hooks) require a non-empty `name` and
//! `description`, while manifest-only config singletons (settings / mcp_server / plugin / ignore)
//! are exempt — their payload is the document, so an empty description is legitimate (permissive
//! per-kind validity, C-OPEN-QUESTIONS).

use crate::diag::Diagnostic;
use crate::ir::{Artifact, Project, Unit};
use std::collections::HashMap;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

pub fn check(project: &Project) -> Vec<Diagnostic> {
    check_with_overrides(project, &[])
}

/// [`check`] where conditional duplicates are selected with `--param` overrides.
pub(super) fn check_with_overrides(
    project: &Project,
    overrides: &[(String, String)],
) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    if project.info.name.trim().is_empty() {
        out.push(Diagnostic::error(
            &rules::WLS001,
            "project `name` is empty in weaft.yaml",
        ));
    }
    if project.info.version.trim().is_empty() {
        out.push(Diagnostic::error(
            &rules::WLS001,
            "project `version` is empty in weaft.yaml",
        ));
    }

    out.extend(super::per_unit(project, |unit| check_unit(unit, overrides)));
    out
}

/// Prose and duplicate checks for one unit: a name may repeat across plugins, not within one.
fn check_unit(unit: Unit<'_>, overrides: &[(String, String)]) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    for artifact in unit.artifacts() {
        if is_prose(artifact.kind) {
            check_prose(artifact, &mut out);
            check_name_format(artifact, &mut out);
        }
    }
    for (first, artifact) in duplicates(unit, &crate::ir::unit_hosts(unit), overrides) {
        let first_path = first.source_path.display();
        out.push(
            Diagnostic::error(
                &rules::WLX001,
                format!(
                    "{} `{}` is declared more than once",
                    artifact.kind.serde_name(),
                    artifact.frontmatter.name,
                ),
            )
            .with_artifact(artifact.kind, &artifact.frontmatter.name)
            .with_help(format!("first declaration at {first_path}")),
        );
    }

    out
}

/// Two conditional declarations conflict only if a selected host can see both.
pub fn duplicates<'a>(
    unit: Unit<'a>,
    hosts: &[&weaft_hosts::capability::HostCapabilities],
    overrides: &[(String, String)],
) -> Vec<(&'a Artifact, &'a Artifact)> {
    let mut seen: HashMap<_, Vec<&Artifact>> = HashMap::new();
    let mut conflicts = Vec::new();
    let params = std::cell::OnceCell::new();
    for artifact in unit.artifacts() {
        let key = (artifact.kind, &artifact.frontmatter.name);
        let previous = seen.entry(key).or_default();
        if let Some(&first) = previous.iter().find(|first| {
            if first.frontmatter.when.is_none() && artifact.frontmatter.when.is_none() {
                return true;
            }
            let values = params.get_or_init(|| {
                crate::params::resolve_for_selection(&unit.info().parameters, overrides)
            });
            // Invalid conditions have their own diagnostics.
            hosts.iter().any(|host| {
                unit.info().targets.supports(host.id)
                    && [*first, artifact].iter().all(|item| {
                        matches!(
                            crate::compile::lint_artifact_enabled_for(item, host, values),
                            Ok(Some(true))
                        )
                    })
            })
        }) {
            conflicts.push((first, artifact));
        }
        previous.push(artifact);
    }
    conflicts
}

/// Does this kind carry author-facing prose metadata that hosts route on? The four Markdown kinds
/// do; hooks.json and the manifest-only singletons (their payload *is* the document) do not.
fn is_prose(kind: ArtifactKind) -> bool {
    matches!(
        kind,
        ArtifactKind::Instruction
            | ArtifactKind::Skill
            | ArtifactKind::Subagent
            | ArtifactKind::Command
    )
}

/// Artifact names must match `[a-z0-9][a-z0-9._-]*`: lowercase alphanumeric start, then any
/// combination of lowercase alphanumeric, `.`, `_`, `-`. No path separators or whitespace.
/// The pattern mirrors file-system–safe slug conventions used by every host.
fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && chars
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

/// Flag a prose artifact whose `name` violates the slug convention.
fn check_name_format(artifact: &Artifact, out: &mut Vec<Diagnostic>) {
    let name = &artifact.frontmatter.name;
    if !name.trim().is_empty() && !is_valid_name(name) {
        out.push(
            Diagnostic::error(
                &rules::WLS002,
                format!(
                    "{} name `{name}` is not a valid slug",
                    artifact.kind.serde_name(),
                ),
            )
            .with_location(artifact.source_path.display().to_string())
            .with_help(
                "names must match [a-z0-9][a-z0-9._-]* (lowercase, no spaces or path separators)",
            ),
        );
    }
}

/// Require a non-empty `name`/`description` on one prose artifact. The diagnostic names the kind
/// (`skill`/`subagent`/…) so the existing skill/subagent messages are preserved verbatim.
pub fn check_prose(artifact: &Artifact, out: &mut Vec<Diagnostic>) {
    let kind = artifact.kind.serde_name();
    if artifact.frontmatter.name.trim().is_empty() {
        out.push(
            Diagnostic::error(&rules::WLS001, format!("{kind} `name` is empty"))
                .with_location(artifact.source_path.display().to_string()),
        );
    }
    if artifact.frontmatter.description.trim().is_empty() {
        out.push(
            Diagnostic::error(&rules::WLS001, format!("{kind} `description` is empty"))
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_help("a description is required so hosts can route to the artifact"),
        );
    }
}

#[cfg(test)]
#[path = "required_kind_aware_required_tests.rs"]
mod kind_aware_required_tests;

#[cfg(test)]
#[path = "required_duplicate_name_tests.rs"]
mod duplicate_name_tests;

#[cfg(test)]
#[path = "required_name_format_tests.rs"]
mod name_format_tests;
