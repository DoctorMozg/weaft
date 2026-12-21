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
use crate::overrides::{AuthoredLeaf, OverrideView};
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
/// declarations to [`crate::overrides::select`] using the same artifact and host ID. Report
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
mod tests {
    use crate::ir::{Artifact, ArtifactMeta};
    use crate::overrides::{OverrideView, select};
    use crate::params::ParamValues;
    use crate::pipeline::resolve::{Resolved, Scope, resolve};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_hosts::capability::{self, HostCapabilities};
    use weaft_hosts::kind::ArtifactKind;
    use yaml_serde::Value;

    // The map-stage surface under test. `MappedFields` is the ordered
    // `Vec<(String, yaml_serde::Value)>` the serialize stage consumes; `FieldTransformSet`
    // is the injected decorator seam; `NoTransforms` is its no-op impl.
    use crate::pipeline::map::{FieldTransformSet, MappedFields, NoTransforms, map_fields};

    /// The artifact's selected override block for `host`, with no declared parameters.
    fn view(art: &Artifact, host: &str) -> OverrideView {
        select(art, host, &BTreeMap::new(), &ParamValues::new()).expect("valid override block")
    }

    /// Map `art` through its own override view with no parameters.
    fn map(
        resolved: &Resolved<'_>,
        art: &Artifact,
        transforms: &dyn FieldTransformSet,
    ) -> MappedFields {
        map_fields(resolved, art, &view(art, resolved.host_id), transforms)
    }

    /// Real Claude/Cursor skill frontmatter, copied verbatim from
    /// `examples/quickstart/skills/safe-deleter.md`: `allowed_tools`/`model` live under the
    /// `targets.claude-code` override block, `globs`/`always_apply` under `targets.cursor`.
    /// The `map` stage reads these from `targets.<host>`, not from top-level frontmatter.
    const SAFE_DELETER_FM: &str = "\
name: safe-deleter
description: Deletes files on request, but never destructively without confirmation.
targets:
  claude-code:
    allowed_tools:
      - Read
      - Bash
    model: claude-sonnet-4-5
  cursor:
    globs:
      - \"**/*\"
    always_apply: false
";

    /// Real subagent frontmatter, copied from `examples/quickstart/agents/code-reviewer.md`:
    /// `tools`/`model`/`readonly`/`is_background` are TOP-LEVEL fields, so the map stage reads
    /// them via `FieldSource::TopLevel` from `ArtifactMeta::fields`.
    const CODE_REVIEWER_FM: &str = "\
name: code-reviewer
description: Expert code reviewer. Use proactively after code changes to catch bugs and security issues.
tools:
  - Read
  - Grep
  - Bash
model: inherit
readonly: true
is_background: false
";

    /// Deserialize an [`ArtifactMeta`] from a frontmatter YAML block (mirrors the proven
    /// `ir.rs` `v2_artifact_ir_tests` pattern).
    fn parse_meta(fm: &str) -> ArtifactMeta {
        yaml_serde::from_str(fm).expect("frontmatter must deserialize into ArtifactMeta")
    }

    /// Build an artifact of `kind` from a frontmatter block plus a body.
    fn artifact_from(kind: ArtifactKind, fm: &str, body: &str) -> Artifact {
        Artifact {
            kind,
            frontmatter: parse_meta(fm),
            body: body.to_string(),
            source_path: PathBuf::from(format!("{}/x.md", kind.as_str())),
        }
    }

    fn host(id: &str) -> &'static HostCapabilities {
        capability::by_id(id).unwrap_or_else(|| panic!("host {id} must exist"))
    }

    /// The value emitted under `key`, if the mapped output contains it. Ordered lookup over the
    /// `Vec<(String, Value)>` the serialize stage will frame.
    fn value_for<'a>(mapped: &'a MappedFields, key: &str) -> Option<&'a Value> {
        mapped.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// The emitted keys in order — the determinism contract is that this equals the declared
    /// field-map order.
    fn keys_in_order(mapped: &MappedFields) -> Vec<&str> {
        mapped.iter().map(|(k, _)| k.as_str()).collect()
    }

    /// Read a `Value` sequence as a `Vec<&str>` for terse assertions.
    fn as_str_seq(value: &Value) -> Vec<&str> {
        value
            .as_sequence()
            .expect("expected a YAML sequence value")
            .iter()
            .filter_map(Value::as_str)
            .collect()
    }

    #[test]
    fn claude_skill_allowed_tools_value_is_sourced_from_the_override_block() {
        // The critical pin: Resolve the safe-deleter Skill cell for claude-code and map
        // its fields with NoTransforms. The output must contain `allowed-tools` whose value is
        // the sequence [Read, Bash] authored under `targets.claude-code.allowed_tools` — i.e.
        // sourced from the per-target override block, NOT from top-level frontmatter and NOT
        // absent. `model` must likewise come from the same override block.
        let claude = host("claude-code");
        let art = artifact_from(ArtifactKind::Skill, SAFE_DELETER_FM, "# body\n");
        let resolved = resolve(&art, claude, Scope::Project);

        let mapped = map(&resolved, &art, &NoTransforms);

        // The emitted key is the hyphenated `allowed-tools` (v1 casing), present and non-empty.
        let allowed = value_for(&mapped, "allowed-tools").expect(
            "claude skill output must contain an `allowed-tools` key sourced from \
             targets.claude-code.allowed_tools — it is missing, so the value was not \
             read from the override block",
        );
        assert_eq!(
            as_str_seq(allowed),
            ["Read", "Bash"],
            "allowed-tools value must be the [Read, Bash] sequence from the \
             targets.claude-code override block",
        );

        // `model` is also override-sourced (targets.claude-code.model).
        let model = value_for(&mapped, "model")
            .and_then(Value::as_str)
            .expect("claude skill output must carry the override-sourced `model`");
        assert_eq!(
            model, "claude-sonnet-4-5",
            "model must be read from the targets.claude-code override block",
        );

        // The canonical (un-hyphenated) source key must NOT leak through unrecased.
        assert!(
            value_for(&mapped, "allowed_tools").is_none(),
            "the emitted key must be the recased `allowed-tools`, never the canonical \
             `allowed_tools`",
        );
    }

    #[test]
    fn cursor_skill_omits_name_and_emits_override_sourced_keys() {
        // Cursor's Skill field-map has NO `name` rule (the v1 .mdc snapshot omits it), emits the
        // camelCase `alwaysApply` from targets.cursor.always_apply, and `globs` from
        // targets.cursor.globs.
        let cursor = host("cursor");
        let art = artifact_from(ArtifactKind::Skill, SAFE_DELETER_FM, "# body\n");
        let resolved = resolve(&art, cursor, Scope::Project);

        let mapped = map(&resolved, &art, &NoTransforms);

        assert!(
            value_for(&mapped, "name").is_none(),
            "cursor skill frontmatter must NOT emit a `name` key (v1 .mdc fidelity)",
        );

        let always_apply = value_for(&mapped, "alwaysApply")
            .and_then(Value::as_bool)
            .expect("cursor skill output must carry the camelCase `alwaysApply` key");
        assert!(
            !always_apply,
            "always_apply is authored false under targets.cursor — its mapped value must be false",
        );

        let globs = value_for(&mapped, "globs")
            .map(as_str_seq)
            .expect("cursor skill output must carry `globs` from the targets.cursor block");
        assert_eq!(
            globs,
            ["**/*"],
            "globs value must come from the targets.cursor override block",
        );

        // The override source key for always_apply is snake_case; only the recased key emits.
        assert!(
            value_for(&mapped, "always_apply").is_none(),
            "cursor must emit only the camelCase `alwaysApply`, not the canonical `always_apply`",
        );
    }

    #[test]
    fn claude_subagent_maps_top_level_tools_field() {
        // Subagent fields are top-level on the artifact, so the Claude Subagent `tools` rule
        // (`FieldSource::TopLevel("tools")`) reads from `ArtifactMeta::fields` and emits `tools`.
        let claude = host("claude-code");
        let art = artifact_from(
            ArtifactKind::Subagent,
            CODE_REVIEWER_FM,
            "You review code.\n",
        );
        let resolved = resolve(&art, claude, Scope::Project);

        let mapped = map(&resolved, &art, &NoTransforms);

        let tools = value_for(&mapped, "tools")
            .map(as_str_seq)
            .expect("claude subagent output must carry the top-level `tools` field");
        assert_eq!(
            tools,
            ["Read", "Grep", "Bash"],
            "tools must be read from the top-level frontmatter (FieldSource::TopLevel)",
        );

        // Structural name/description map through too (both TopLevel on the subagent cell).
        assert_eq!(
            value_for(&mapped, "name").and_then(Value::as_str),
            Some("code-reviewer"),
            "subagent `name` is a top-level structural field and must map",
        );
    }

    /// Map a claude-code subagent built from `fm`, for the ADR-0015 flag-source tests.
    fn map_claude_subagent(fm: &str) -> MappedFields {
        let art = artifact_from(ArtifactKind::Subagent, fm, "You review code.\n");
        map(
            &resolve(&art, host("claude-code"), Scope::Project),
            &art,
            &NoTransforms,
        )
    }

    /// Subagent frontmatter with the given raw YAML lines appended after `name`/`description`.
    fn subagent_fm(extra: &str) -> String {
        format!("name: worker\ndescription: Does work.\n{extra}")
    }

    #[test]
    fn claude_subagent_readonly_true_emits_disallowed_tools_after_model() {
        // ADR-0015 §2: Claude has no readonly key, so `readonly: true` becomes a deny list of
        // the write tools, emitted after `model`. `is_background: false` emits nothing.
        let mapped = map_claude_subagent(CODE_REVIEWER_FM);

        assert_eq!(
            keys_in_order(&mapped),
            ["name", "description", "tools", "model", "disallowedTools"],
        );
        assert_eq!(
            value_for(&mapped, "disallowedTools").map(as_str_seq),
            Some(vec!["Write", "Edit", "NotebookEdit"]),
        );
        assert!(value_for(&mapped, "background").is_none());
        assert!(value_for(&mapped, "readonly").is_none());
    }

    #[test]
    fn claude_subagent_is_background_true_emits_background_true() {
        let mapped = map_claude_subagent(&subagent_fm("readonly: false\nis_background: true\n"));

        assert_eq!(value_for(&mapped, "background"), Some(&Value::Bool(true)));
        assert!(
            value_for(&mapped, "disallowedTools").is_none(),
            "readonly: false must not emit a deny list",
        );
        assert!(value_for(&mapped, "is_background").is_none());
    }

    #[test]
    fn claude_subagent_both_flags_true_emit_both_fixed_values_in_order() {
        let mapped = map_claude_subagent(&subagent_fm("readonly: true\nis_background: true\n"));

        assert_eq!(
            keys_in_order(&mapped),
            ["name", "description", "disallowedTools", "background"],
        );
        assert_eq!(
            value_for(&mapped, "disallowedTools").map(as_str_seq),
            Some(vec!["Write", "Edit", "NotebookEdit"]),
        );
        assert_eq!(value_for(&mapped, "background"), Some(&Value::Bool(true)));
    }

    #[test]
    fn claude_subagent_flags_absent_false_or_non_bool_emit_nothing() {
        // Only a YAML boolean `true` triggers the flag; a quoted "true" is a string, not a flag.
        for extra in [
            "",
            "readonly: false\nis_background: false\n",
            "readonly: \"true\"\nis_background: \"true\"\n",
        ] {
            let mapped = map_claude_subagent(&subagent_fm(extra));
            assert_eq!(
                keys_in_order(&mapped),
                ["name", "description"],
                "frontmatter extra {extra:?} must emit neither flag",
            );
        }
    }

    #[test]
    fn output_field_order_equals_the_declared_field_map_order() {
        // C-DETERMINISM: the mapped output order is exactly the cell's field-map declaration
        // order. The Claude Skill field-map declares name, description, allowed_tools, model;
        // emitted as name, description, allowed-tools, model — in that order.
        let claude = host("claude-code");
        let art = artifact_from(ArtifactKind::Skill, SAFE_DELETER_FM, "# body\n");
        let resolved = resolve(&art, claude, Scope::Project);

        let mapped = map(&resolved, &art, &NoTransforms);

        assert_eq!(
            keys_in_order(&mapped),
            ["name", "description", "allowed-tools", "model"],
            "mapped fields must be emitted in the declared field-map order (determinism)",
        );
    }

    #[test]
    fn no_transforms_leaves_the_generic_mapping_unchanged() {
        // The `NoTransforms` no-op must not perturb the generic field-map result: mapping with
        // it produces exactly the same ordered (key, value) pairs as the field-map dictates.
        let claude = host("claude-code");
        let art = artifact_from(ArtifactKind::Skill, SAFE_DELETER_FM, "# body\n");
        let resolved = resolve(&art, claude, Scope::Project);

        let mapped = map(&resolved, &art, &NoTransforms);

        // Full, exact shape: keys in order + their generic values, all sourced from the override blocks.
        assert_eq!(
            keys_in_order(&mapped),
            ["name", "description", "allowed-tools", "model"]
        );
        assert_eq!(
            value_for(&mapped, "name").and_then(Value::as_str),
            Some("safe-deleter"),
        );
        assert_eq!(
            value_for(&mapped, "allowed-tools").map(as_str_seq),
            Some(vec!["Read", "Bash"]),
        );
        assert_eq!(
            value_for(&mapped, "model").and_then(Value::as_str),
            Some("claude-sonnet-4-5"),
        );
    }

    /// A stub transform set that overrides exactly ONE field (`developer_instructions`) and
    /// leaves every other field to the generic mapping. This is the decorator-behavior probe:
    /// the hook fires only for the field flagged `transform: true` in the codex subagent cell,
    /// returning a synthesized value; all other fields must still flow generically.
    struct OnlyDeveloperInstructions;

    impl FieldTransformSet for OnlyDeveloperInstructions {
        fn transform(
            &self,
            _host_id: &str,
            _kind: ArtifactKind,
            field: &str,
            current: Option<Value>,
            _artifact: &Artifact,
        ) -> Option<Value> {
            if field == "developer_instructions" {
                Some(Value::String("SYNTHESIZED BODY".to_string()))
            } else {
                // Decorator: defer to whatever the generic read produced for every other field.
                current
            }
        }
    }

    /// Build the `permissions: {defaultMode: acceptEdits}` mapping the quickstart declares as its
    /// `settings:` singleton — a nested mapping, to prove the expansion preserves inner structure.
    fn settings_singleton_value() -> Value {
        yaml_serde::from_str("permissions:\n  defaultMode: acceptEdits\n")
            .expect("settings singleton fixture must be valid YAML")
    }

    #[test]
    fn singleton_settings_expand_into_mapped_fields_not_empty() {
        // The config-singleton correctness pin (regression for the silently-dropped `{}` bug):
        // the claude-code Settings cell has an EMPTY field-map, but the artifact carries its
        // payload under `__singleton` (Artifact::from_singleton). `map_fields` must expand that
        // mapping's top-level pairs into the output so the JSON serializer frames real content —
        // here the nested `permissions` mapping, NOT an empty output and NOT a literal
        // `__singleton` key.
        let claude = host("claude-code");
        let art = Artifact::from_singleton(
            ArtifactKind::Settings,
            "settings",
            settings_singleton_value(),
        );
        let resolved = resolve(&art, claude, Scope::Project);

        let mapped = map(&resolved, &art, &NoTransforms);

        assert!(
            !mapped.is_empty(),
            "a declared Settings singleton must map to non-empty fields, not be dropped to `{{}}`",
        );

        // The inner `permissions` key/value must surface verbatim (nesting preserved).
        let permissions = value_for(&mapped, "permissions").expect(
            "the singleton's top-level `permissions` key must expand into the mapped fields",
        );
        let expected: Value = yaml_serde::from_str("defaultMode: acceptEdits\n")
            .expect("expected nested mapping must parse");
        assert_eq!(
            permissions, &expected,
            "the expanded value must equal the nested mapping verbatim (JSON handles nesting)",
        );

        // The storage key must never leak as a literal emitted field.
        assert!(
            !keys_in_order(&mapped).contains(&"__singleton"),
            "the `__singleton` storage key must not leak into the mapped output",
        );
    }

    #[test]
    fn singleton_mcp_server_expands_inner_object_fields() {
        // The McpServer singleton packs the inner server object (`{command, args}`) under
        // `__singleton`; its cell field-map is empty too. The expansion must surface `command`
        // and `args` so `.mcp.json` carries the real server object rather than `{}`.
        let claude = host("claude-code");
        let value: Value =
            yaml_serde::from_str("command: npx\nargs:\n  - \"-y\"\n  - server-filesystem\n")
                .expect("mcp server fixture must be valid YAML");
        let art = Artifact::from_singleton(ArtifactKind::McpServer, "fs", value);
        let resolved = resolve(&art, claude, Scope::Project);

        let mapped = map(&resolved, &art, &NoTransforms);

        assert_eq!(
            value_for(&mapped, "command").and_then(Value::as_str),
            Some("npx"),
            "the mcp server's `command` must expand into the mapped fields",
        );
        assert_eq!(
            value_for(&mapped, "args").map(as_str_seq),
            Some(vec!["-y", "server-filesystem"]),
            "the mcp server's `args` sequence must expand into the mapped fields",
        );
        assert!(
            !keys_in_order(&mapped).contains(&"__singleton"),
            "the `__singleton` storage key must not leak into the mapped output",
        );
    }

    #[test]
    fn a_stub_transform_overrides_one_field_and_leaves_the_rest_generic() {
        // Decorator behavior (ADR-0002): the codex subagent cell flags `developer_instructions`
        // with `transform: true`, so the hook computes it; `name`/`description` are transform:
        // false and must still map generically from the top-level frontmatter. This proves the
        // transform is a narrow per-field decorator over the generic map, not a wholesale rewrite.
        let codex = host("codex");
        let art = artifact_from(
            ArtifactKind::Subagent,
            CODE_REVIEWER_FM,
            "You review code.\n",
        );
        let resolved = resolve(&art, codex, Scope::Project);

        let mapped = map(&resolved, &art, &OnlyDeveloperInstructions);

        // The single transform-flagged field carries the synthesized value.
        assert_eq!(
            value_for(&mapped, "developer_instructions").and_then(Value::as_str),
            Some("SYNTHESIZED BODY"),
            "the transform-flagged field must take the hook's value",
        );

        // Every non-flagged field is untouched by the hook — still the generic read.
        assert_eq!(
            value_for(&mapped, "name").and_then(Value::as_str),
            Some("code-reviewer"),
            "name is transform:false — the stub must leave it to the generic mapping",
        );
        assert_eq!(
            value_for(&mapped, "description").and_then(Value::as_str),
            Some(
                "Expert code reviewer. Use proactively after code changes to catch bugs and \
                 security issues."
            ),
            "description is transform:false — the stub must leave it to the generic mapping",
        );
    }
}
