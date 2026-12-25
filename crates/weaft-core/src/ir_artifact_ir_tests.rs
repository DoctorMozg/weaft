//! Generic `Artifact` IR + manifest singletons.
//!
//! Pins the v2 IR types: the kind-tagged [`Artifact`]/`ArtifactMeta` that *retains* the
//! per-target `Targets` override blocks, the extended [`ProjectInfo`] singletons
//! (`settings`/`mcp_servers`/`ignore`/`plugin`), `PluginIdentity`, and the
//! `Unit::skills()`/`agents()` kind accessors.

use super::*;
use crate::test_support::artifact;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

/// Real Claude/Cursor skill frontmatter, copied verbatim from
/// `examples/quickstart/skills/safe-deleter.md`: `allowed_tools`/`model` live under the
/// `targets.claude-code` override block, `globs`/`always_apply` under `targets.cursor`.
/// The point is that these stay in `targets`, NOT in top-level `fields`.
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
/// `tools`/`model`/`readonly`/`is_background` are TOP-LEVEL fields (the subagent authoring
/// shape), so they must land in `ArtifactMeta::fields` (the `FieldSource::TopLevel` site).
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

/// Look up a key inside a YAML mapping value, mirroring the proven access pattern in
/// `weaft-targets/src/yaml.rs` (this yaml_serde version keys mappings by `Value`).
fn map_get<'a>(value: &'a yaml_serde::Value, key: &str) -> Option<&'a yaml_serde::Value> {
    value
        .as_mapping()?
        .get(yaml_serde::Value::String(key.to_string()))
}

/// Deserialize an `ArtifactMeta` from a frontmatter YAML block.
fn parse_meta(fm: &str) -> ArtifactMeta {
    yaml_serde::from_str(fm).expect("frontmatter must deserialize into ArtifactMeta")
}

#[test]
fn agent_metadata_survives_the_generic_form() {
    let yaml = "name: a\ndescription: d\ntools: [Read]\nmodel: fast\nreadonly: true\nis_background: true\n";
    let agent: AgentMeta = yaml_serde::from_str(yaml).unwrap();
    let back = ArtifactMeta::from_agent_meta(agent.clone()).to_agent_meta();
    assert_eq!(
        yaml_serde::to_value(back).unwrap(),
        yaml_serde::to_value(agent).unwrap()
    );
}

#[test]
fn skill_override_fields_land_in_targets_not_top_level_fields() {
    // Regression guard: `targets.claude-code.allowed_tools` MUST be reachable
    // via `meta.targets.override_for("claude-code")` (the override block), and MUST NOT be
    // flattened into the top-level `fields` map. If a future refactor folds override blocks
    // into `fields`, `override_for` returns None here and the test fails — by design.
    let meta = parse_meta(SAFE_DELETER_FM);

    let claude = meta
        .targets
        .override_for("claude-code")
        .expect("claude-code override block must be retained under `targets`");
    let allowed = map_get(claude, "allowed_tools")
        .and_then(yaml_serde::Value::as_sequence)
        .expect("allowed_tools must live inside the claude-code override block");
    let tools: Vec<&str> = allowed
        .iter()
        .filter_map(yaml_serde::Value::as_str)
        .collect();
    assert_eq!(
        tools,
        ["Read", "Bash"],
        "allowed_tools value must come from the targets.claude-code override block",
    );

    // And it must NOT have leaked into top-level `fields`.
    assert!(
        !meta.fields.contains_key("allowed_tools"),
        "override-block fields must NOT be flattened into top-level `fields`",
    );
    // The whole `targets` block itself must not appear as an opaque top-level field.
    assert!(
        !meta.fields.contains_key("targets"),
        "`targets` is structural and must not be captured into the opaque `fields` map",
    );
}

#[test]
fn cursor_override_fields_also_stay_under_targets() {
    // The cursor override block carries `globs`/`always_apply`; these are read by
    // `FieldSource::TargetOverride` too, so they must stay under `targets`, not `fields`.
    let meta = parse_meta(SAFE_DELETER_FM);

    let cursor = meta
        .targets
        .override_for("cursor")
        .expect("cursor override block must be retained under `targets`");
    let always_apply = map_get(cursor, "always_apply")
        .and_then(yaml_serde::Value::as_bool)
        .expect("always_apply must live inside the cursor override block");
    assert!(
        !always_apply,
        "always_apply is authored as false in the fixture"
    );
    assert!(
        !meta.fields.contains_key("globs") && !meta.fields.contains_key("always_apply"),
        "cursor override fields must not leak into top-level `fields`",
    );
}

#[test]
fn subagent_top_level_fields_land_in_fields_map() {
    // Subagent fields are authored top-level (not under `targets`), so they are exactly the
    // `FieldSource::TopLevel` site: `ArtifactMeta::fields`. `name`/`description` are
    // structural and must NOT appear in `fields` (they are their own fields).
    let meta = parse_meta(CODE_REVIEWER_FM);

    assert_eq!(meta.name, "code-reviewer");
    assert!(
        !meta.fields.contains_key("name") && !meta.fields.contains_key("description"),
        "structural name/description must not be captured into the opaque `fields` map",
    );

    let tools = meta
        .fields
        .get("tools")
        .and_then(yaml_serde::Value::as_sequence)
        .expect("top-level `tools:` list must be accessible as a top-level field");
    let tool_names: Vec<&str> = tools.iter().filter_map(yaml_serde::Value::as_str).collect();
    assert_eq!(tool_names, ["Read", "Grep", "Bash"]);

    // model/readonly/is_background are also top-level subagent fields.
    assert_eq!(
        meta.fields.get("model").and_then(yaml_serde::Value::as_str),
        Some("inherit"),
    );
    assert_eq!(
        meta.fields
            .get("readonly")
            .and_then(yaml_serde::Value::as_bool),
        Some(true),
    );
    assert_eq!(
        meta.fields
            .get("is_background")
            .and_then(yaml_serde::Value::as_bool),
        Some(false),
    );
}

#[test]
fn kind_override_parses_from_frontmatter() {
    // C-SOURCE-LAYOUT: an artifact MAY override its kind via a `kind:` frontmatter field.
    // `kind: subagent` must deserialize into `Some(ArtifactKind::Subagent)` and must NOT be
    // captured into the opaque `fields` map (it is the structural `kind_override`).
    let fm = "name: x\ndescription: y\nkind: subagent\n";
    let meta = parse_meta(fm);
    assert_eq!(meta.kind_override, Some(ArtifactKind::Subagent));
    assert!(
        !meta.fields.contains_key("kind"),
        "`kind` is the structural override field, not opaque top-level data",
    );
}

#[test]
fn kind_override_absent_is_none() {
    // No `kind:` field → no override; the folder decides the kind.
    let meta = parse_meta("name: x\ndescription: y\n");
    assert_eq!(meta.kind_override, None);
}

#[test]
fn unit_skills_returns_only_skill_kind_artifacts() {
    // `Unit::skills()` filters the unit's artifacts by kind. Build a mixed-kind project and
    // assert only the Skill-kind artifacts come back (and `agents()` only Subagent-kind).
    let project = Project {
        info: minimal_info(),
        artifacts: vec![
            artifact(ArtifactKind::Skill, "alpha"),
            artifact(ArtifactKind::Subagent, "reviewer"),
            artifact(ArtifactKind::Skill, "beta"),
            artifact(ArtifactKind::Instruction, "house-rules"),
        ],
        root: PathBuf::from("/tmp/proj"),
        collection: None,
        warnings: Vec::new(),
    };

    let unit = project.units()[0];
    let skill_names: Vec<&str> = unit.skills().map(|s| s.frontmatter.name.as_str()).collect();
    assert_eq!(
        skill_names,
        ["alpha", "beta"],
        "skills() must return only Skill-kind artifacts, in order",
    );

    let agent_names: Vec<&str> = unit.agents().map(|a| a.frontmatter.name.as_str()).collect();
    assert_eq!(
        agent_names,
        ["reviewer"],
        "agents() must return only Subagent-kind artifacts",
    );
}

#[test]
fn project_info_singletons_deserialize_when_present() {
    // C-SOURCE-LAYOUT manifest singletons: settings/mcp_servers/ignore deserialize from
    // weaft.yaml when present. `plugin` carries a permissive PluginIdentity (name + extra).
    let yaml = "\
name: demo
version: 0.1.0
settings:
  theme: dark
mcp_servers:
  fs:
    command: fs-server
  search:
    command: search-server
ignore:
  - \"target/\"
  - \".git/\"
plugin:
  name: demo-plugin
  version: 1.2.3
  homepage: https://example.test
";
    let info: ProjectInfo =
        yaml_serde::from_str(yaml).expect("manifest with singletons must deserialize");

    assert!(
        info.settings.is_some(),
        "settings singleton must be parsed when present"
    );
    assert_eq!(
        info.mcp_servers
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["fs", "search"],
        "mcp_servers must deserialize keyed by server name",
    );
    assert_eq!(info.ignore, ["target/", ".git/"]);

    let plugin = info
        .plugin
        .expect("plugin identity must parse when present");
    assert_eq!(plugin.name, "demo-plugin");
    assert_eq!(plugin.version.as_deref(), Some("1.2.3"));
    assert!(
        plugin.extra.contains_key("homepage"),
        "unknown plugin keys must be captured permissively into `extra` (C-OPEN-QUESTIONS)",
    );
}

#[test]
fn project_info_singletons_default_when_absent() {
    // Absence must produce defaults, not errors: empty mcp_servers/ignore, None settings,
    // None plugin. A bare manifest (the v1 shape) must still deserialize unchanged.
    let info: ProjectInfo =
        yaml_serde::from_str("name: demo\nversion: 0.1.0\n").expect("bare manifest must parse");

    assert!(info.settings.is_none(), "absent settings → None");
    assert!(
        info.mcp_servers.is_empty(),
        "absent mcp_servers → empty map"
    );
    assert!(info.ignore.is_empty(), "absent ignore → empty vec");
    assert!(info.plugin.is_none(), "absent plugin → None");
}

// --- helpers ---

fn minimal_info() -> ProjectInfo {
    yaml_serde::from_str("name: demo\nversion: 0.1.0\n").expect("minimal manifest")
}
