//! Which authored field names a host registry reads, and where. Shared by the field passes.

use crate::pipeline::resolve::{Placement, Resolved};
use std::collections::BTreeSet;
use weaft_hosts::capability::{self, FieldRule, FieldSource, KindCapabilities};
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::Value;

/// The two positions from which a rule can emit an authored value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FieldPosition {
    TopLevel,
    Override,
}

/// Constants and transforms supply their own values, even when their keys match.
pub(super) fn authored_position(rule: &FieldRule) -> Option<FieldPosition> {
    if rule.emitted.is_none()
        || (rule.transform && rule.canonical != FieldSource::TopLevel("tools"))
    {
        return None;
    }

    match rule.canonical {
        FieldSource::TopLevel(_) | FieldSource::TopLevelFlag { .. } => {
            Some(FieldPosition::TopLevel)
        },
        FieldSource::TargetOverride(_) => Some(FieldPosition::Override),
        FieldSource::Const { .. } => None,
    }
}

/// Discover canonical keys from the whole registry, including unselected hosts.
pub(super) fn known_fields(kind: ArtifactKind) -> BTreeSet<&'static str> {
    let mut known: BTreeSet<_> = capability::all()
        .iter()
        .copied()
        .chain([&capability::PI_SUBAGENTS])
        .flat_map(|host| host.kinds.get(kind).field_map.0)
        .filter(|rule| authored_position(rule).is_some())
        .map(|rule| rule.canonical.key())
        .collect();
    if kind == ArtifactKind::Subagent {
        known.extend(crate::profiles::PROFILE_FIELDS);
    }
    known
}

/// Override rows added after the top-level known-name policy was fixed (ADR-0032 D6). They make
/// a key known at override positions only, so the same key at the top level stays unknown.
const OVERRIDE_ONLY: &[&str] = &[
    "argument_hint",
    "max_turns",
    "color",
    "omit_claude_md",
    "memory",
    "isolation",
    "model_reasoning_effort",
];

/// The names a top-level key is checked against: [`known_fields`] without [`OVERRIDE_ONLY`],
/// plus top-level fallback aliases read by host override rows (ADR-0049).
pub(super) fn top_level_known(kind: ArtifactKind) -> BTreeSet<&'static str> {
    let mut known = known_fields(kind);
    known.retain(|key| !OVERRIDE_ONLY.contains(key));
    known.extend(capability::top_level_fallback_keys(kind));
    known
}

/// Empty values and false flags carry no intent for the field lint rules.
pub(super) fn is_set(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Sequence(items) => !items.is_empty(),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

/// A mapping preserves an authored field only at the position the host actually reads.
pub(super) fn emits_at(cell: &KindCapabilities, position: FieldPosition, key: &str) -> bool {
    cell.field_map
        .0
        .iter()
        .any(|rule| rule.canonical.key() == key && authored_position(rule) == Some(position))
}

/// Whether `resolved` reads top-level `key`, directly or through a scoped fallback alias.
pub(super) fn emits_top_level(resolved: &Resolved<'_>, key: &str) -> bool {
    if emits_at(resolved.cell, FieldPosition::TopLevel, key) {
        return true;
    }
    let Some(canonical) = capability::canonical_for_top_level_fallback(
        resolved.host_id,
        resolved.effective_kind,
        key,
    ) else {
        return false;
    };
    if resolved.placement == Placement::Package
        && capability::is_project_only_field(resolved.host_id, resolved.effective_kind, canonical)
    {
        return false;
    }
    emits_at(resolved.cell, FieldPosition::Override, canonical)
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
