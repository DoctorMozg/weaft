//! Report authored override leaves that the host's scoped cell does not read (ADR-0032 D6).

use super::restrictions::restriction_help;
use crate::diag::Diagnostic;
use crate::ir::{Artifact, Unit};
use crate::lint::conditions::LintScope;
use crate::lint::fields::{authored_position, edit_distance};
use crate::pipeline::overrides::{self, AuthoredLeaf};
use crate::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use std::collections::BTreeSet;
use weaft_hosts::capability::{self, FieldSource, KindCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLC003, WLC005};

/// Report every authored override leaf, active or not, that its host's scoped cell does not read
/// at the override position (ADR-0032 D6). Malformed branches leave sibling advisories intact.
pub(super) fn check_override_leaves(
    unit: Unit<'_>,
    artifact: &Artifact,
    known: &BTreeSet<&str>,
    findings: &mut Vec<Diagnostic>,
    lint: LintScope<'_>,
) {
    let scope = Scope::for_unit(unit);
    let declared = &unit.info().parameters;
    for id in artifact.frontmatter.targets.overrides.keys() {
        let Some(host) = unit.info().targets.host(id) else {
            continue;
        };
        let host = lint.host(host);
        if !lint.includes(artifact, host) {
            continue;
        }
        let resolved = resolve(artifact, host, scope);
        let field_mapped = matches!(
            resolved.placement,
            Placement::Project | Placement::Package | Placement::Inline
        );
        let reads_mapped = overrides::reads_mapped_overrides(artifact.kind, &resolved);
        for leaf in overrides::structurally_valid_leaves(artifact, host.id, declared) {
            let role_description = resolved.is_reference_file() && leaf.key == "description";
            if !role_description
                && ((field_mapped && reads_mapped && reads_override(&resolved, &leaf.key))
                    || resolved
                        .cell
                        .omitted_on_purpose
                        .iter()
                        .any(|field| field.key == leaf.key))
            {
                continue;
            }
            let finding = unread_override(artifact, &resolved, &leaf, known, reads_mapped)
                .with_project_source(&artifact.source_path, &unit.project.root);
            findings.push(finding);
        }
    }
}

/// A WLC003 for a key known elsewhere in the registry, else a WLC005 with migration help.
fn unread_override(
    artifact: &Artifact,
    resolved: &Resolved<'_>,
    leaf: &AuthoredLeaf,
    known: &BTreeSet<&str>,
    reads_mapped: bool,
) -> Diagnostic {
    let host = resolved.host_id;
    let cell = resolved.cell;
    let key = leaf.key.as_str();
    let path = leaf.field_path();
    let mut finding = if known.contains(key) {
        let finding = Diagnostic::warning(
            &WLC003,
            format!("weaft does not emit the authored `{path}` field for `{host}`"),
        );
        if artifact.kind == ArtifactKind::Subagent && matches!(key, "readonly" | "tools") {
            finding.with_help(restriction_help(artifact, cell, key))
        } else {
            finding
        }
    } else {
        let finding = Diagnostic::warning(&WLC005, format!("unknown field `{path}`"));
        match reads_mapped
            .then(|| override_help(cell, host, key))
            .flatten()
        {
            Some(help) => finding.with_help(help),
            None => finding,
        }
    };
    finding = finding
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_host(host)
        .with_field(Some(host), key)
        .with_leaf(path);
    finding
}

/// Name the canonical key for a native-cased key, else the closest key the host reads there.
fn override_help(cell: &KindCapabilities, host: &str, key: &str) -> Option<String> {
    let emitted_match = |override_only: bool| {
        cell.field_map.0.iter().find(|rule| {
            rule.emitted == Some(key)
                && rule.canonical.key() != key
                && authored_position(rule).is_some()
                && (!override_only || override_keys(cell, host).any(|k| k == rule.canonical.key()))
        })
    };
    if let Some(rule) = emitted_match(true).or_else(|| emitted_match(false)) {
        return Some(format!(
            "`{host}` reads `{}` and emits it as `{key}`.",
            rule.canonical.key()
        ));
    }
    override_keys(cell, host)
        .filter_map(|candidate| edit_distance(key, candidate).map(|distance| (distance, candidate)))
        .min()
        .map(|(_, candidate)| format!("Did you mean `{candidate}`?"))
}

/// The keys a cell reads at the override position: override rows and override-first rows.
fn override_keys<'a>(
    cell: &'a KindCapabilities,
    host: &'a str,
) -> impl Iterator<Item = &'static str> + 'a {
    cell.field_map
        .0
        .iter()
        .filter(|rule| rule.emitted.is_some())
        .filter_map(move |rule| match rule.canonical {
            FieldSource::TargetOverride(key) => Some(key),
            source if capability::reads_override_first(host, cell.kind, source.key()) => {
                Some(source.key())
            },
            _ => None,
        })
}

fn reads_override(resolved: &Resolved<'_>, key: &str) -> bool {
    if resolved.placement == Placement::Package
        && capability::is_project_only_field(resolved.host_id, resolved.effective_kind, key)
    {
        return false;
    }
    override_keys(resolved.cell, resolved.host_id).any(|read| read == key)
}

#[cfg(test)]
#[path = "override_leaves_tests.rs"]
mod tests;
