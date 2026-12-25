//! The `lint.allow` selectors: which artifacts are exempt from which rules.

use super::aliases::ALIASES;
use super::block::{issue_diagnostic, named_entries, note_inactive};
use crate::diag::{ArtifactRef, Diagnostic};
use crate::ir::{Artifact, Project};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{self, Level, Scope, SetResolution};
use yaml_serde::{Mapping, Value};

/// The rule set and artifact identities covered by one allow entry.
pub(super) struct Allowance<'a> {
    pub(super) rules: SetResolution,
    artifacts: Vec<Selected<'a>>,
}

/// An artifact picked by a selector, with the plugin it belongs to (`None` outside plugins).
type Selected<'a> = (Option<&'a str>, &'a Artifact);

impl Allowance<'_> {
    /// Match the compiler's canonical identity, including the authored name of a plugin, within
    /// the plugin that raised the finding.
    pub(super) fn matches(&self, reference: &ArtifactRef, plugin: Option<&str>) -> bool {
        self.artifacts.iter().any(|(owner, artifact)| {
            *owner == plugin
                && artifact.kind == reference.kind
                && artifact.frontmatter.name == reference.name
        })
    }
}

/// Validate exact selector collisions across the map and keep a rule set per artifact list.
pub(super) fn resolve_allowances<'a>(
    block: &Mapping,
    project: &'a Project,
    profiles: &[&str],
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Allowance<'a>> {
    let entries = named_entries(block, "allow", diagnostics);
    note_inactive(entries.iter().map(|(key, _)| *key), profiles, diagnostics);
    // Level resolution detects ID/alias collisions; set resolution combines overlapping selectors.
    let keys: Vec<_> = entries
        .iter()
        .map(|(key, _)| ((*key).to_owned(), Level::Off))
        .collect();
    let validation = rules::resolve_levels(rules::all(), Scope::EmbeddedCompiler, ALIASES, &keys);
    diagnostics.extend(validation.issues().iter().filter_map(issue_diagnostic));

    keys.into_iter()
        .zip(entries)
        .map(|((key, _), (_, value))| Allowance {
            rules: rules::resolve_set(
                rules::all(),
                Scope::EmbeddedCompiler,
                ALIASES,
                std::slice::from_ref(&key),
            ),
            artifacts: allow_artifacts(project, &key, value, diagnostics),
        })
        .collect()
}

/// Decode one allow list with independent diagnostics for each malformed selector.
fn allow_artifacts<'a>(
    project: &'a Project,
    key: &str,
    value: &Value,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Selected<'a>> {
    let Some(items) = value.as_sequence() else {
        diagnostics.push(Diagnostic::error(
            &rules::WLF001,
            format!("lint.allow.{key} expects a list of artifact selectors, got {value:?}"),
        ));
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            if let Some(selector) = item.as_str() {
                return select_artifact(project, selector, diagnostics);
            }
            diagnostics.push(Diagnostic::error(
                &rules::WLF001,
                format!("lint.allow.{key} expects string artifact selectors, got {item:?}"),
            ));
            None
        })
        .collect()
}

/// Resolve bare names and qualified selectors against artifacts that are actually declared.
///
/// In a collection a selector spans every unit. One that matches the same artifact in two plugins
/// is ambiguous: there is no plugin-qualified selector yet (follow-up to alignment.md A3).
fn select_artifact<'a>(
    project: &'a Project,
    selector: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Selected<'a>> {
    let qualified = selector.split_once(':');
    let mut selected = project
        .units()
        .into_iter()
        .flat_map(|unit| {
            unit.artifacts()
                .iter()
                .map(move |a| (unit.plugin_name(), a))
        })
        .filter(|(_, artifact)| match qualified {
            Some(parts) => qualified_parts(artifact) == parts,
            None => artifact.frontmatter.name == selector,
        });
    let Some(first) = selected.next() else {
        diagnostics.push(Diagnostic::warning(
            &rules::WLF004,
            format!("unknown lint.allow artifact selector `{selector}`"),
        ));
        return None;
    };
    let mut candidates: Vec<_> = std::iter::once(first)
        .chain(selected)
        .map(|(plugin, artifact)| {
            let (kind, name) = qualified_parts(artifact);
            plugin.map_or_else(
                || format!("{kind}:{name}"),
                |plugin| format!("{plugin}/{kind}:{name}"),
            )
        })
        .collect();
    // A bare name must match one declaration; a qualified selector may match repeated
    // declarations of one artifact (reported by WLX001) but not the same artifact in two plugins.
    let declarations = candidates.len();
    candidates.sort_unstable();
    candidates.dedup();
    let ambiguous = if qualified.is_none() {
        declarations > 1
    } else {
        candidates.len() > 1
    };
    if ambiguous {
        diagnostics.push(Diagnostic::error(
            &rules::WLF001,
            format!(
                "ambiguous lint.allow artifact selector `{selector}` matches multiple declarations ({})",
                candidates.join(", ")
            ),
        ));
        return None;
    }
    Some(first)
}

/// Singleton selectors use stable manifest keys, even when a plugin has an authored name.
fn qualified_parts(artifact: &Artifact) -> (&'static str, &str) {
    match artifact.kind {
        ArtifactKind::Settings => ("manifest", "settings"),
        ArtifactKind::McpServer => ("manifest", "mcp"),
        ArtifactKind::Plugin => ("manifest", "plugin"),
        ArtifactKind::Ignore => ("manifest", "ignore"),
        kind => (kind.serde_name(), &artifact.frontmatter.name),
    }
}
