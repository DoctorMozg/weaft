//! Dated value tables for host model fields (ADR-0030) and the one pure lookup over them.
//!
//! A subagent's top-level `model` is a canonical value: a Claude tier alias, `inherit`, or a
//! vendor id. Antigravity maps the canonical value through [`ANTIGRAVITY_MODEL_ALIASES`] or reads
//! an explicit native override checked against [`ANTIGRAVITY_MODEL_NATIVE`]. Codex never derives
//! a value from the canonical one: its `model` and `model_reasoning_effort` rows read only the
//! effective `targets.codex` override. Every other host passes values through unchanged.
//!
//! ## Codex effort evidence
//!
//! ADR-0039 admits exactly the efforts that every model advertises in every bundled
//! `codex-rs/models-manager/models.json` from the floor `rust-v0.173.0` to the pin
//! `rust-v0.177.4`, hidden models included:
//! - The ten stable tags ship two catalogs: blob `56e0f43c` (14 models, sha256 `d50b6749`)
//!   through 0.177.1 and blob `4a770ec9` (15 models, sha256 `46a084eb`) from 0.177.2. Both
//!   intersect to `low | medium | high | xhigh`. `max`, `ultra` and `persistent` are each missing
//!   from some model, so they are held, as are unknown, empty and whitespace-padded values.
//! - Every tagged `codex-rs/core/config.schema.json` declares `ReasoningEffort` as an open string
//!   (`minLength: 1`, "advertised by the model"), so the catalogs, not the schema, are the
//!   vocabulary.
//! - `scripts/codex-effort-catalog.sh` verifies the tags, blobs and hashes and writes the catalog
//!   fixture that the CLI tests intersect and compare with [`CODEX_REASONING_EFFORTS`].

use crate::kind::ArtifactKind;

/// The outcome of looking up one selected value for a host field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MappedValue {
    /// No value was authored, so the host field stays absent.
    Absent,
    /// The host value to emit.
    Mapped(String),
    /// The authored value the host cannot take; the field is omitted.
    Rejected { value: String },
}

/// A closed value table for one host field, pinned to its source and review date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValueTable {
    pub host: &'static str,
    pub kind: ArtifactKind,
    pub field: &'static str,
    pub source: &'static str,
    pub checked_on: &'static str,
    /// `(accepted value, emitted value)` pairs; matching is case-sensitive.
    pub entries: &'static [(&'static str, &'static str)],
}

/// Canonical subagent `model` values Antigravity derives a native model from (ADR-0030 item 4).
pub const ANTIGRAVITY_MODEL_ALIASES: ValueTable = ValueTable {
    host: "antigravity",
    kind: ArtifactKind::Subagent,
    field: "model",
    source: "ADR-0030 determination 4: legacy antigravity_rendering.py l.76-81 alias map",
    checked_on: "2026-12-14",
    entries: &[
        ("opus", "pro"),
        ("fable", "pro"),
        ("sonnet", "inherit"),
        ("haiku", "flash"),
        ("inherit", "inherit"),
    ],
};

/// Native values an explicit `targets.antigravity.model` override may take (ADR-0030 item 9).
pub const ANTIGRAVITY_MODEL_NATIVE: ValueTable = ValueTable {
    host: "antigravity",
    kind: ArtifactKind::Subagent,
    field: "model",
    source: "ADR-0030 determination 4: staff-confirmed targets on Antigravity CLI v1.4.2",
    checked_on: "2026-12-14",
    entries: &[("pro", "pro"), ("flash", "flash"), ("inherit", "inherit")],
};

/// Codex `model_reasoning_effort` values every bundled model advertises in every catalog from
/// the floor to the pinned release (ADR-0039).
pub const CODEX_REASONING_EFFORTS: ValueTable = ValueTable {
    host: "codex",
    kind: ArtifactKind::Subagent,
    field: "model_reasoning_effort",
    source: "openai/codex rust-v0.177.4 models.json (sha256 46a084eb), stable tags from rust-v0.173.0",
    checked_on: "2026-12-17",
    entries: &[
        ("low", "low"),
        ("medium", "medium"),
        ("high", "high"),
        ("xhigh", "xhigh"),
    ],
};

static TABLES: &[ValueTable] = &[
    ANTIGRAVITY_MODEL_ALIASES,
    ANTIGRAVITY_MODEL_NATIVE,
    CODEX_REASONING_EFFORTS,
];

/// Every dated value table, in declaration order.
pub fn tables() -> &'static [ValueTable] {
    TABLES
}

/// How a host field admits a value.
#[derive(Clone, Copy)]
enum Policy {
    Table(&'static ValueTable),
    /// A nonempty native identifier with no surrounding whitespace (Codex model slugs).
    Slug,
}

fn canonical_policy(host: &str, kind: ArtifactKind, field: &str) -> Option<Policy> {
    match (host, kind, field) {
        ("antigravity", ArtifactKind::Subagent, "model") => {
            Some(Policy::Table(&ANTIGRAVITY_MODEL_ALIASES))
        },
        ("codex", ArtifactKind::Subagent, "model") => Some(Policy::Slug),
        ("codex", ArtifactKind::Subagent, "model_reasoning_effort") => {
            Some(Policy::Table(&CODEX_REASONING_EFFORTS))
        },
        _ => None,
    }
}

fn override_policy(host: &str, kind: ArtifactKind, field: &str) -> Option<Policy> {
    match (host, kind, field) {
        ("antigravity", ArtifactKind::Subagent, "model") => {
            Some(Policy::Table(&ANTIGRAVITY_MODEL_NATIVE))
        },
        _ => canonical_policy(host, kind, field),
    }
}

/// Whether this host field checks its values against a table or a native contract.
pub fn has_policy(host: &str, kind: ArtifactKind, field: &str) -> bool {
    canonical_policy(host, kind, field).is_some()
}

/// Look up a value that reached `host`'s `field` from the source's canonical position.
///
/// Fields without a policy pass the value through; `None` is always [`MappedValue::Absent`].
pub fn lookup(host: &str, kind: ArtifactKind, field: &str, value: Option<&str>) -> MappedValue {
    apply(canonical_policy(host, kind, field), value)
}

/// Look up a value authored in the host's own `targets.<host>` override block.
pub fn lookup_override(
    host: &str,
    kind: ArtifactKind,
    field: &str,
    value: Option<&str>,
) -> MappedValue {
    apply(override_policy(host, kind, field), value)
}

fn apply(policy: Option<Policy>, value: Option<&str>) -> MappedValue {
    let Some(value) = value else {
        return MappedValue::Absent;
    };
    let mapped = match policy {
        None => Some(value),
        Some(Policy::Table(table)) => table
            .entries
            .iter()
            .find(|(from, _)| *from == value)
            .map(|&(_, to)| to),
        Some(Policy::Slug) => (!value.is_empty() && value.trim() == value).then_some(value),
    };
    match mapped {
        Some(mapped) => MappedValue::Mapped(mapped.to_owned()),
        None => MappedValue::Rejected {
            value: value.to_owned(),
        },
    }
}
