//! The `map` stage — field-map application by [`weaft_hosts::capability::FieldSource`] plus
//! the transform-hook seam.
//!
//! `map` is the fourth pipeline stage (parse → resolve → render → **map** → serialize → emit →
//! merge). It turns the canonical artifact fields into the host-keyed, ordered output fields the
//! serialize stage frames, driven entirely by the resolved cell's [`weaft_hosts::capability::FieldMap`].
//! For each [`weaft_hosts::capability::FieldRule`] it:
//!
//! - skips the rule when `emitted` is `None` (the drop tier of ADR-0002);
//! - reads the canonical value from the source the rule's [`weaft_hosts::capability::FieldSource`]
//!   names — `TargetOverride` from the effective `targets.<host>` block (how skill fields are
//!   authored), `TopLevel` from the structural `name`/`description` or the flattened `fields` map
//!   (how subagent fields are authored). This source distinction is the keystone of this stage.
//!   A row listed in [`weaft_hosts::capability::OVERRIDE_FIRST`] reads the effective override
//!   first, and a row with a [`weaft_hosts::model_aliases`] policy maps or rejects its value;
//! - when `transform` is set, defers the value to the injected [`FieldTransformSet`] hook (a
//!   per-field decorator over the generic read, ADR-0002), otherwise uses the generic read;
//! - emits the value under the recased `emitted` key, omitting absent (`None`) values — matching
//!   the v1 `frontmatter()` behavior of dropping `None`.
//!
//! Output order equals the field-map declaration order (C-DETERMINISM). The stage is pure: it
//! reads only matrix data + the IR + the injected transform set, with no serializer or emission
//! dependency, which is why it lives in core.

use crate::diag::Diagnostic;
use crate::ir::{Artifact, SINGLETON_KEY};
use crate::pipeline::overrides::{AuthoredLeaf, OverrideView};
use crate::pipeline::resolve::Resolved;
use std::path::Path;
use weaft_hosts::capability::{self, FieldSource, FlagEmit};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::model_aliases::{self, MappedValue};
use weaft_hosts::rules::WLC017;
use yaml_serde::Value;

/// The ordered output of the `map` stage: `(emitted_key, value)` pairs in field-map order, ready
/// for the serialize stage to frame.
pub type MappedFields = Vec<(String, Value)>;

/// The transform-hook seam (ADR-0002): a per-`(host, kind, field)` decorator over the generic
/// field-map read. The trait lives in core so [`map_fields`] stays pure; the concrete impls live
/// in `weaft-targets`, injected here as `&dyn FieldTransformSet`.
pub trait FieldTransformSet {
    /// Compute the value for a field flagged `transform: true`. `current` is whatever the generic
    /// read produced for that field; a decorator impl may use it, replace it, or drop it
    /// (returning `None`). `field` is the canonical field name; `kind` is the effective kind.
    #[expect(
        clippy::too_many_arguments,
        reason = "the hook needs the full (host, kind, field, current, artifact) decision context \
                  to decorate one field's value; collapsing into a params struct would obscure the \
                  per-field decorator contract"
    )]
    fn transform(
        &self,
        host_id: &str,
        kind: ArtifactKind,
        field: &str,
        current: Option<Value>,
        artifact: &Artifact,
    ) -> Option<Value>;
}

/// The no-op transform set: every field flows through the generic mapping unchanged. Most hosts
/// need no transforms, so this is the default seam (ADR-0002).
pub struct NoTransforms;

impl FieldTransformSet for NoTransforms {
    fn transform(
        &self,
        _host_id: &str,
        _kind: ArtifactKind,
        _field: &str,
        current: Option<Value>,
        _artifact: &Artifact,
    ) -> Option<Value> {
        current
    }
}

/// Apply the resolved cell's field-map to an artifact, producing ordered output fields.
///
/// Iterates the field-map in declaration order; for each non-dropped rule it reads the canonical
/// value (per its [`FieldSource`]), optionally routes it through the `transforms` hook, and emits
/// the result under the recased key. Absent values are omitted.
///
/// # Migrating Rust callers
///
/// Resolve the artifact and host with [`crate::pipeline::resolve::resolve`] and resolve the
/// owning unit's parameters with [`crate::params::resolve`]. Pass those parameters and the unit's
/// declarations to [`crate::pipeline::overrides::select`] using the same artifact and host ID. Report
/// selection errors with plugin and source attribution and withhold emission on error.
///
/// Pass the selected view to `Target::preflight` and `Target::validate_artifact` before rendering,
/// then to this function with the target's transforms. Preflight collects compile-owned errors
/// across selected artifacts. Add plugin and source attribution and withhold on errors from
/// either validation step. Use [`mapped_value_findings`] with the matching view and project root
/// to report attributed warnings for values the mapper omits.
#[must_use]
pub fn map_fields(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    view: &OverrideView,
    transforms: &dyn FieldTransformSet,
) -> MappedFields {
    // Config-singleton cells (claude `settings.json` / `.mcp.json`) carry an empty field-map but
    // the whole payload packed under `SINGLETON_KEY` (`Artifact::from_singleton`). With no rules
    // to iterate, the generic loop below would emit nothing and the serializer would frame `{}`,
    // silently dropping the declared content. Expand the singleton mapping's top-level pairs here
    // so the document carries real fields. Guarded on the empty field-map so non-singleton
    // artifacts (which always have a populated field-map) are unaffected and the `SINGLETON_KEY`
    // sentinel never leaks as a literal field.
    if resolved.cell.field_map.0.is_empty() {
        return expand_singleton(artifact);
    }

    let mut out: MappedFields = Vec::new();
    for rule in resolved.cell.field_map.0 {
        let Some(emitted) = rule.emitted else {
            continue;
        };
        let canonical_key = rule.canonical.key();
        // A rejected value is reported by `mapped_value_findings`; the field is omitted here.
        let generic = select_value(resolved, artifact, view, rule.canonical).unwrap_or(None);
        let value = if rule.transform {
            transforms.transform(
                resolved.host_id,
                resolved.effective_kind,
                canonical_key,
                generic,
                artifact,
            )
        } else {
            generic
        };
        if let Some(value) = value {
            out.push((emitted.to_string(), value));
        }
    }
    out
}

/// A selected value the host field cannot take (ADR-0030 item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedField {
    /// The canonical field name.
    pub field: &'static str,
    /// The authored position: a full override path or the top-level key.
    pub path: String,
    /// The rejected value, exactly as authored.
    pub value: String,
}

/// Every field of the resolved cell whose selected value its host rejects, in field-map order.
#[must_use]
pub fn rejected_fields(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    view: &OverrideView,
) -> Vec<RejectedField> {
    resolved
        .cell
        .field_map
        .0
        .iter()
        .filter(|rule| rule.emitted.is_some())
        .filter_map(|rule| select_value(resolved, artifact, view, rule.canonical).err())
        .collect()
}

/// One WLC017 warning per rejected field, attributed to the artifact, host, plugin and the
/// artifact's source path relative to `root`. Build and lint share this exact form.
#[must_use]
pub fn mapped_value_findings(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    view: &OverrideView,
    root: &Path,
) -> Vec<Diagnostic> {
    rejected_fields(resolved, artifact, view)
        .into_iter()
        .map(|rejected| {
            let path = escape_controls(&rejected.path);
            let value = escape_controls(&rejected.value);
            let release_clause = release_clause(resolved, rejected.field, &value);
            Diagnostic::warning(
                &WLC017,
                format!(
                    "`{path}` rejected value `{value}`: `{}` omits the `{}` field{release_clause}",
                    resolved.host_id, rejected.field,
                ),
            )
            .with_artifact(artifact.kind, &artifact.frontmatter.name)
            .with_host(resolved.host_id)
            .with_plugin(resolved.plugin)
            .with_project_source(&artifact.source_path, root)
        })
        .collect()
}

fn escape_controls(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() || matches!(character, '\u{2028}' | '\u{2029}') {
            escaped.extend(character.escape_debug());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

/// Name the pinned release when the Codex effort table alone judged the value (ADR-0039 D7); every
/// other row keeps its message unchanged.
fn release_clause(resolved: &Resolved<'_>, field: &str, value: &str) -> String {
    let mut matching = model_aliases::tables().iter().filter(|table| {
        table.host == resolved.host_id
            && table.kind == resolved.effective_kind
            && table.field == field
    });
    match (matching.next(), matching.next()) {
        (Some(table), None) if *table == model_aliases::CODEX_REASONING_EFFORTS => format!(
            "; `{value}` is outside weaft's accepted Codex effort vocabulary for {}",
            table.source
        ),
        _ => String::new(),
    }
}

/// Read one rule's value and pass it through the host's mapped-value policy, if any.
fn select_value(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    view: &OverrideView,
    source: FieldSource,
) -> Result<Option<Value>, RejectedField> {
    let field = source.key();
    let (value, leaf) = read_source(resolved, artifact, view, source);
    let (host, kind) = (resolved.host_id, resolved.effective_kind);
    if !model_aliases::has_policy(host, kind, field) {
        return Ok(value);
    }
    let path = leaf.map_or_else(|| field.to_owned(), |leaf| leaf.field_path().to_string());
    let text = match value {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text),
        Some(other) => {
            let value = yaml_serde::to_string(&other).unwrap_or_default();
            return Err(RejectedField {
                field,
                path,
                value: value.trim_end().to_owned(),
            });
        },
    };
    let outcome = if leaf.is_some() {
        model_aliases::lookup_override(host, kind, field, text.as_deref())
    } else {
        model_aliases::lookup(host, kind, field, text.as_deref())
    };
    match outcome {
        MappedValue::Absent => Ok(None),
        MappedValue::Mapped(mapped) => Ok(Some(Value::String(mapped))),
        MappedValue::Rejected { value } => Err(RejectedField { field, path, value }),
    }
}

/// The value a rule reads and, when it came from the override block, the leaf that supplied it.
fn read_source<'v>(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    view: &'v OverrideView,
    source: FieldSource,
) -> (Option<Value>, Option<&'v AuthoredLeaf>) {
    let key = source.key();
    let reads_override = match source {
        FieldSource::TargetOverride(_) => true,
        FieldSource::TopLevel(_) => {
            capability::reads_override_first(resolved.host_id, resolved.effective_kind, key)
        },
        FieldSource::Const { .. } | FieldSource::TopLevelFlag { .. } => false,
    };
    if reads_override {
        if view.is_unresolved(key) {
            return (None, None);
        }
        if let Some(value) = view.get(key) {
            return (Some(value.clone()), view.leaf(key));
        }
    }
    let value = read_canonical(artifact, source).or_else(|| match source {
        FieldSource::TopLevel(_) => {
            capability::field_default(resolved.host_id, resolved.effective_kind, key)
                .map(flag_value)
        },
        _ => None,
    });
    (value, None)
}

/// The YAML value of a fixed flag emission.
fn flag_value(emit: FlagEmit) -> Value {
    match emit {
        FlagEmit::Bool(b) => Value::Bool(b),
        FlagEmit::List(items) => items
            .iter()
            .map(|i| Value::String((*i).to_string()))
            .collect(),
    }
}

/// Expand a config singleton's packed value into ordered output fields.
///
/// A singleton artifact ([`Artifact::from_singleton`]) stores its opaque document under
/// [`SINGLETON_KEY`] in `frontmatter.fields`. When that value is a mapping, its top-level
/// `(key, value)` pairs become the mapped fields verbatim (nested values pass through untouched —
/// the serializer handles nesting). `yaml_serde::Mapping` preserves source/insertion order, so
/// the output is deterministic across runs of the same input (C-DETERMINISM). A missing or
/// non-mapping `SINGLETON_KEY` yields no fields rather than panicking.
fn expand_singleton(artifact: &Artifact) -> MappedFields {
    let Some(Value::Mapping(mapping)) = artifact.frontmatter.fields.get(SINGLETON_KEY) else {
        return MappedFields::new();
    };
    mapping
        .iter()
        .filter_map(|(key, value)| Some((key.as_str()?.to_string(), value.clone())))
        .collect()
}

/// Read a base field's value from the source its [`FieldSource`] names.
///
/// `TopLevel("name")`/`("description")` read the structural fields; any other `TopLevel(key)`
/// reads the flattened `fields` map. `TopLevelFlag` emits its fixed value only for a YAML boolean
/// `true`. `TargetOverride` rows read the effective view instead. Values are cloned out.
fn read_canonical(artifact: &Artifact, source: FieldSource) -> Option<Value> {
    match source {
        FieldSource::TargetOverride(_) => None,
        FieldSource::TopLevel("name") => Some(Value::String(artifact.frontmatter.name.clone())),
        FieldSource::TopLevel("description") => {
            Some(Value::String(artifact.frontmatter.description.clone()))
        },
        FieldSource::TopLevel(key) => artifact.frontmatter.fields.get(key).cloned(),
        FieldSource::Const { value, .. } => Some(Value::String(value.to_string())),
        FieldSource::TopLevelFlag { key, emit } => match artifact.frontmatter.fields.get(key) {
            Some(Value::Bool(true)) => Some(flag_value(emit)),
            _ => None,
        },
    }
}

#[cfg(test)]
#[path = "map_tests.rs"]
mod tests;
