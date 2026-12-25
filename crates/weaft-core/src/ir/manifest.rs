use super::model_profiles::ModelProfiles;
use super::parameter::Parameter;
use super::shared_resource::SharedResourceDecl;
use super::targets::{Targets, deserialize_project_targets};
use super::template_import::TemplateImport;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Carries a YAML decoding error from the lint subtree to the lint command.
pub(crate) const INVALID_LINT_TAG: &str = "weaft-invalid-lint";

/// Contents of `weaft.yaml`: project-wide metadata, target config, shared parameters, and
/// the manifest-only singleton config (`settings` / `mcp_servers` / `ignore` / `plugin`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectInfo {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub meta: Meta,
    #[serde(default, deserialize_with = "deserialize_project_targets")]
    pub targets: Targets,
    #[serde(default)]
    pub parameters: BTreeMap<String, Parameter>,
    /// Explicit per-host selections for roles that opt into a model tier.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_profiles: ModelProfiles,
    /// Modules whose macros every prose body sees as bare names (ADR-0043). Root manifest only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub template_imports: Vec<TemplateImport>,
    /// Package resources declared once for a collection (ADR-0044).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_resources: Vec<SharedResourceDecl>,
    /// Opaque host settings document (ADR-0004 singleton). Carried verbatim and
    /// emitted by hosts whose `Settings` cell is native (e.g. `.claude/settings.json`).
    #[serde(default)]
    pub settings: Option<yaml_serde::Value>,
    /// MCP server declarations, keyed by server name (ADR-0004 singleton). Each entry is
    /// opaque; at parse time they are aggregated into one `mcpServers`-enveloped document emitted
    /// by hosts whose `McpServer` cell is native (e.g. claude-code's repo-root `.mcp.json`).
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, yaml_serde::Value>,
    /// Ignore patterns (ADR-0004 singleton). Emitted to hosts with a native ignore
    /// file; empty means no synthetic ignore artifact is produced.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// Optional plugin identity (ADR-0004 singleton).
    #[serde(default)]
    pub plugin: Option<PluginIdentity>,
    /// Raw lint config, validated only by the lint command.
    #[serde(
        default,
        deserialize_with = "deserialize_lint",
        skip_serializing_if = "Option::is_none"
    )]
    pub lint: Option<yaml_serde::Value>,
    /// Raw `plugins_dir:` value; `Some` iff the key exists, `plugins_dir:` (null) included.
    /// Validated only in collection mode (ADR-0012 item 1), so a flat project never reads it.
    #[serde(default, deserialize_with = "key_present", skip_serializing)]
    pub plugins_dir: Option<yaml_serde::Value>,
    /// Raw `marketplace:` value (ADR-0013 item 11), typed only in collection mode.
    #[serde(default, deserialize_with = "key_present", skip_serializing)]
    pub marketplace: Option<yaml_serde::Value>,
}

/// Record that a key exists, keeping its raw value (an explicit null becomes `Some(Null)`).
fn key_present<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<yaml_serde::Value>, D::Error> {
    yaml_serde::Value::deserialize(deserializer).map(Some)
}

/// Preserve explicit YAML null so lint can distinguish it from an absent block.
fn deserialize_lint<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<yaml_serde::Value>, D::Error> {
    yaml_serde::Value::deserialize(deserializer).map(Some)
}

/// Plugin identity declared in `weaft.yaml`. Validation begins permissive
/// (ADR-0010): only `name` is required; any other key is captured into `extra`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginIdentity {
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    /// Any plugin key beyond `name`/`version`, captured verbatim so the schema can grow
    /// without breaking older manifests.
    #[serde(flatten)]
    pub extra: BTreeMap<String, yaml_serde::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Meta {
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}
