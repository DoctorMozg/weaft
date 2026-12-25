//! Declarative field maps: where each canonical field is read and under which key it is emitted.

use serde::Serialize;

use crate::kind::ArtifactKind;

/// Where the `map` stage reads a canonical field's value on the source artifact.
/// Each field picks its own source, so one map can mix top-level and override fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldSource {
    /// Read this key from the artifact's per-target override block for the host.
    TargetOverride(&'static str),
    /// Read an authored top-level field unchanged, `name` and `description` included.
    TopLevel(&'static str),
    /// A host-required constant with no source field (ADR-0008: opencode's `mode: subagent`).
    Const {
        field: &'static str,
        value: &'static str,
    },
    /// A boolean top-level field: YAML `true` emits the fixed `emit` value, anything else
    /// emits nothing (ADR-0015 M-a; richer rewrites stay a transform hook).
    TopLevelFlag { key: &'static str, emit: FlagEmit },
}

/// The fixed value a [`FieldSource::TopLevelFlag`] emits when its flag is `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlagEmit {
    Bool(bool),
    List(&'static [&'static str]),
}

/// A host fact list pinned to the doc page it came from and the day it was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatedList {
    pub items: &'static [&'static str],
    pub source: &'static str,
    pub checked_on: &'static str,
}

/// A canonical field a host cell drops on purpose, with the doc that says it has no such key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OmittedField {
    pub key: &'static str,
    pub source: &'static str,
    pub checked_on: &'static str,
}

impl FieldSource {
    /// The inner field name, independent of which source the value comes from.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            FieldSource::TargetOverride(k)
            | FieldSource::TopLevel(k)
            | FieldSource::Const { field: k, .. }
            | FieldSource::TopLevelFlag { key: k, .. } => k,
        }
    }
}

/// A top-level row that reads the effective `targets.<host>` value first (ADR-0031 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverrideFirst {
    pub host: &'static str,
    pub kind: ArtifactKind,
    pub field: &'static str,
}

/// Rows whose host reads its own override before the base value; other rows keep their source.
pub const OVERRIDE_FIRST: &[OverrideFirst] = &[
    OverrideFirst {
        host: "codex",
        kind: ArtifactKind::Skill,
        field: "description",
    },
    OverrideFirst {
        host: "codex",
        kind: ArtifactKind::Subagent,
        field: "description",
    },
    OverrideFirst {
        host: "antigravity",
        kind: ArtifactKind::Skill,
        field: "description",
    },
    OverrideFirst {
        host: "antigravity",
        kind: ArtifactKind::Subagent,
        field: "description",
    },
    OverrideFirst {
        host: "antigravity",
        kind: ArtifactKind::Subagent,
        field: "model",
    },
    OverrideFirst {
        host: "claude-code",
        kind: ArtifactKind::Subagent,
        field: "tools",
    },
    OverrideFirst {
        host: "claude-code",
        kind: ArtifactKind::Subagent,
        field: "effort",
    },
];

/// Whether `host` reads `field` of `kind` from its effective override before the base value.
#[must_use]
pub fn reads_override_first(host: &str, kind: ArtifactKind, field: &str) -> bool {
    OVERRIDE_FIRST
        .iter()
        .any(|row| row.host == host && row.kind == kind && row.field == field)
}

/// The value a top-level row emits when its source field is absent (ADR-0035).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldDefault {
    pub host: &'static str,
    pub kind: ArtifactKind,
    pub field: &'static str,
    pub value: FlagEmit,
}

/// Rows that emit a registry default for an absent source field; other rows omit the field.
pub const FIELD_DEFAULTS: &[FieldDefault] = &[FieldDefault {
    host: "antigravity",
    kind: ArtifactKind::Subagent,
    field: "main_agent",
    value: FlagEmit::Bool(false),
}];

/// The default `host` emits for an absent top-level `field` of `kind`, if it has one.
#[must_use]
pub fn field_default(host: &str, kind: ArtifactKind, field: &str) -> Option<FlagEmit> {
    FIELD_DEFAULTS
        .iter()
        .find(|row| row.host == host && row.kind == kind && row.field == field)
        .map(|row| row.value)
}

/// One field-mapping rule: `emitted: None` drops the field, a different key renames it, and
/// `transform: true` hands the value to the transform hook (ADR-0002).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FieldRule {
    pub canonical: FieldSource,
    pub emitted: Option<&'static str>,
    pub transform: bool,
}

/// An ordered field-map; the slice order is the emission order, so output stays deterministic.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct FieldMap(pub &'static [FieldRule]);

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
