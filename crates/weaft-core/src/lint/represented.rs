//! Check whether each target preserves the project's authored frontmatter.
//!
//! Layers: `restrictions` (tool-restriction help) -> `override_leaves` -> this file.

mod override_leaves;
mod restrictions;

use self::override_leaves::check_override_leaves;
use self::restrictions::{check_claude_readonly, restriction_help};
use super::conditions::LintScope;
use super::fields::{
    FieldPosition, emits_at, emits_top_level, is_set, known_fields, top_level_known,
};
use super::hosts::artifact_hosts;
use crate::diag::{Diagnostic, FieldPath};
use crate::ir::{Artifact, Unit};
use crate::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use crate::profiles;
use std::collections::BTreeSet;
use std::path::Path;
use weaft_hosts::capability::{self, CLAUDE_CODE, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC003;
use weaft_hosts::serfmt::SerFormat;

/// Top-level fields that one host reads; other hosts never report them (ADR-0035).
const SCOPED_FIELDS: &[(ArtifactKind, &str)] = &[(ArtifactKind::Subagent, "main_agent")];

/// Check the fields read by each effective host and the limits of Claude Code's denylist.
pub(super) fn check_artifact_for_hosts(
    unit: Unit<'_>,
    artifact: &Artifact,
    lint: LintScope<'_>,
    includes: impl Fn(&HostCapabilities) -> bool,
) -> Vec<Diagnostic> {
    let mut findings = Vec::new();
    let scope = Scope::for_unit(unit);
    let known = known_fields(artifact.kind);
    if !known.is_empty() {
        let top_level = top_level_known(artifact.kind);
        for host in artifact_hosts(unit, &artifact.frontmatter.targets)
            .into_iter()
            .map(|host| lint.host(host))
            .filter(|host| includes(host) && lint.includes(artifact, host))
        {
            let resolved = resolve(artifact, host, scope);
            if !matches!(
                resolved.placement,
                Placement::Project | Placement::Package | Placement::Inline
            ) || resolved.layout.merge
                || resolved.cell.format == SerFormat::Json
            {
                continue;
            }
            findings.extend(folded_role_description_finding(unit, artifact, &resolved));
            check_host_fields(
                artifact,
                (host, &resolved),
                &top_level,
                &unit.project.root,
                &mut findings,
            );
            if host.id == CLAUDE_CODE.id && artifact.kind == ArtifactKind::Subagent {
                check_claude_readonly(unit, artifact, &mut findings);
            }
        }
    }
    check_override_leaves(unit, artifact, &known, &mut findings, lint);
    check_scoped_fields(unit, artifact, &mut findings, lint);
    findings
}

/// Check top-level fields against one host's cell.
fn check_host_fields(
    artifact: &Artifact,
    (host, resolved): (&HostCapabilities, &Resolved<'_>),
    known: &BTreeSet<&str>,
    root: &Path,
    findings: &mut Vec<Diagnostic>,
) {
    let cell = resolved.cell;
    for (key, value) in &artifact.frontmatter.fields {
        let key = key.as_str();
        if !known.contains(key)
            || !is_set(value)
            || SCOPED_FIELDS.contains(&(artifact.kind, key))
            || emits_top_level(resolved, key)
            || (artifact.kind == ArtifactKind::Subagent && profiles::PROFILE_FIELDS.contains(&key))
            || (key == "model" && profiles::opted_in(artifact))
            || (host.id == "pi"
                && host.agent_supports_tools
                && artifact.kind == ArtifactKind::Subagent
                && key == "readonly")
            || cell.omitted_on_purpose.iter().any(|field| field.key == key)
        {
            continue;
        }
        let mut finding = Diagnostic::warning(
            &WLC003,
            format!(
                "weaft does not emit the authored `{key}` field for `{}`",
                host.id
            ),
        )
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_field(Some(host.id), key)
        .with_leaf(FieldPath::top_level(key))
        .with_source_identity(&artifact.source_path, root);

        if artifact.kind == ArtifactKind::Subagent && matches!(key, "readonly" | "tools") {
            finding = finding.with_help(restriction_help(artifact, cell, key));
        }
        findings.push(finding);
    }
}

/// Top-level description unused by a body-only package role.
fn folded_role_description_finding(
    unit: Unit<'_>,
    artifact: &Artifact,
    resolved: &Resolved<'_>,
) -> Option<Diagnostic> {
    if !resolved.is_reference_file() || artifact.frontmatter.description.trim().is_empty() {
        return None;
    }
    let host = resolved.host_id;
    Some(
        Diagnostic::warning(
            &WLC003,
            format!("weaft does not emit the authored `description` field for `{host}`"),
        )
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_field(Some(host), "description")
        .with_leaf(FieldPath::top_level("description"))
        .with_source_identity(&artifact.source_path, &unit.project.root)
        .with_plugin(unit.plugin_name()),
    )
}

/// A scoped field whose only readers are excluded everywhere the artifact could emit gets one
/// WLC003 per reader; an eligible reader, even an unselected one, keeps it silent.
fn check_scoped_fields(
    unit: Unit<'_>,
    artifact: &Artifact,
    findings: &mut Vec<Diagnostic>,
    lint: LintScope<'_>,
) {
    let scope = Scope::for_unit(unit);
    let hosts = artifact_hosts(unit, &artifact.frontmatter.targets);
    if artifact.frontmatter.when.is_some()
        && !hosts
            .iter()
            .copied()
            .map(|host| lint.host(host))
            .any(|host| lint.includes(artifact, host))
    {
        return;
    }
    for &(kind, key) in SCOPED_FIELDS {
        if artifact.kind != kind || !artifact.frontmatter.fields.contains_key(key) {
            continue;
        }
        let readers: Vec<&'static str> = capability::all()
            .iter()
            .filter(|host| emits_at(host.kinds.get(kind), FieldPosition::TopLevel, key))
            .map(|host| host.id)
            .collect();
        let eligible = hosts
            .iter()
            .copied()
            .map(|host| lint.host(host))
            .filter(|host| lint.includes(artifact, host))
            .any(|host| {
                readers.contains(&host.id)
                    && matches!(
                        resolve(artifact, host, scope).placement,
                        Placement::Project | Placement::Package | Placement::Inline
                    )
            });
        if eligible {
            continue;
        }
        for reader in readers {
            findings.push(
                Diagnostic::warning(
                    &WLC003,
                    format!(
                        "weaft does not emit the authored `{key}` field: only `{reader}` reads it, and no `{reader}` placement compiles this {}",
                        kind.serde_name()
                    ),
                )
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_host(reader)
                .with_field(Some(reader), key)
                .with_leaf(FieldPath::top_level(key))
                .with_project_source(&artifact.source_path, &unit.project.root),
            );
        }
    }
}

#[cfg(test)]
#[path = "represented_tests.rs"]
mod tests;
