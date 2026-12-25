use crate::ir::{Artifact, ArtifactMeta};
use crate::params::ParamValues;
use crate::pipeline::overrides::{OverrideView, select};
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
/// `ir_artifact_ir_tests.rs` pattern).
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

    assert_eq!(
        value_for(&mapped, "name").and_then(Value::as_str),
        Some("safe-deleter"),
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
    let permissions = value_for(&mapped, "permissions")
        .expect("the singleton's top-level `permissions` key must expand into the mapped fields");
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
