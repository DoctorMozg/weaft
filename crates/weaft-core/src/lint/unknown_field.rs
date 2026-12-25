//! Report unrecognized top-level source fields on kinds with authored field mappings. Override
//! positions are reported by the represented-field pass, which reuses [`edit_distance`].

use super::top_level_known;
use crate::diag::Diagnostic;
use crate::ir::{Artifact, SINGLETON_KEY, Unit};
use weaft_hosts::capability::{self, CODEX, FieldSource};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC005;

/// Check top-level authored fields against the top-level known names.
pub(super) fn check_artifact(unit: Unit<'_>, artifact: &Artifact) -> Vec<Diagnostic> {
    let mut findings = Vec::new();
    let known = top_level_known(artifact.kind);
    if known.is_empty() {
        return findings;
    }

    for key in artifact.frontmatter.fields.keys() {
        if key == SINGLETON_KEY || known.contains(key.as_str()) {
            continue;
        }

        let mut finding = Diagnostic::warning(&WLC005, format!("unknown field `{key}`"))
            .with_artifact(artifact.kind, &artifact.frontmatter.name)
            .with_field(None, key)
            .with_source_identity(&artifact.source_path, &unit.project.root);
        let supplied = host_supplies_field(artifact.kind, key);
        let suggestion = known
            .iter()
            .filter_map(|&candidate| {
                edit_distance(key, candidate).map(|distance| (distance, candidate))
            })
            .min()
            .map(|(_, candidate)| format!("Did you mean `{candidate}`?"));
        let help = match (supplied, suggestion) {
            (Some(supplied), Some(suggestion)) => Some(format!("{supplied} {suggestion}")),
            (supplied, suggestion) => supplied.or(suggestion),
        };
        if let Some(help) = help {
            finding = finding.with_help(help);
        }
        findings.push(finding);
    }
    findings
}

/// Explain the generated fields whose names can look like valid source keys.
fn host_supplies_field(kind: ArtifactKind, key: &str) -> Option<String> {
    capability::all().iter().find_map(|host| {
        host.kinds.get(kind).field_map.0.iter().find_map(|rule| {
            let emitted = rule.emitted?;
            if rule.canonical.key() != key {
                return None;
            }
            match rule.canonical {
                FieldSource::Const { value, .. } => {
                    Some(format!("`{}` sets `{emitted}: {value}`.", host.id))
                },
                _ if rule.transform && host.id == CODEX.id && key == "developer_instructions" => {
                    Some(format!(
                        "`{}` fills `{emitted}` from the rendered body.",
                        host.id
                    ))
                },
                _ => None,
            }
        })
    })
}

/// Levenshtein distance for close spellings, with one row sized to the canonical key.
pub(super) fn edit_distance(key: &str, candidate: &str) -> Option<usize> {
    const MAX_DISTANCE: usize = 2;

    let width = candidate.chars().count();
    if key.chars().count().abs_diff(width) > MAX_DISTANCE {
        return None;
    }

    let mut row: Vec<_> = (0..=width).collect();
    for (i, authored) in key.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, canonical) in candidate.chars().enumerate() {
            let above = row[j + 1];
            let cost = usize::from(authored != canonical);
            row[j + 1] = (diagonal + cost).min(row[j] + 1).min(above + 1);
            diagonal = above;
        }
    }

    (row[width] <= MAX_DISTANCE).then_some(row[width])
}

#[cfg(test)]
#[path = "unknown_field_tests.rs"]
mod tests;
