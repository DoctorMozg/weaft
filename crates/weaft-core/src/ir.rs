//! Intermediate representation: the parsed in-memory form of a weaft project.
//!
//! A project is a directory containing a `weaft.yaml` info file, a `skills/` folder of
//! skill `.md` files, an `agents/` folder of subagent `.md` files, and an optional
//! `fragments/` folder of shared Jinja partials. Frontmatter is YAML throughout.
//!
//! ## v2 generic artifact model
//! [`Project`] now carries a single `Vec<Artifact>` rather than separate `skills`/`agents`
//! vectors: every compiled thing is a kind-tagged [`Artifact`]. The pre-v2 [`Skill`] /
//! [`Agent`] types are retained as a migration shim — the [`Unit::skills`] /
//! [`Unit::agents`] accessors filter by kind.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;

/// A fully-loaded weaft project: the `weaft.yaml` info plus every compiled artifact.
#[derive(Debug, Clone)]
pub struct Project {
    pub info: ProjectInfo,
    /// Every artifact, kind-tagged. Skills, subagents, and (later) singleton config all live
    /// here so the pipeline is uniform across the nine [`ArtifactKind`] variants.
    pub artifacts: Vec<Artifact>,
    /// Absolute path to the project root (directory containing `weaft.yaml`).
    pub root: PathBuf,
    /// The plugin collection when `weaft.yaml` sets `plugins_dir:`; `None` for flat projects.
    pub collection: Option<crate::plugin::Collection>,
    /// Parse-time warnings, reported by every command.
    pub warnings: Vec<crate::diag::Diagnostic>,
}

/// One compilation unit: the flat project, a collection's project level, or one plugin.
///
/// A borrowed, `Copy` view, so passes keep taking `&Project` and loop [`Project::units`].
#[derive(Debug, Clone, Copy)]
pub struct Unit<'a> {
    pub project: &'a Project,
    pub plugin: Option<&'a crate::plugin::Plugin>,
}

impl<'a> Unit<'a> {
    /// The plugin's effective info, else the project's.
    pub fn info(self) -> &'a ProjectInfo {
        self.plugin.map_or(&self.project.info, |p| &p.info)
    }

    /// The unit's own artifacts (a collection's project level holds only its singletons).
    pub fn artifacts(self) -> &'a [Artifact] {
        self.plugin.map_or(self.project.artifacts.as_slice(), |p| {
            p.artifacts.as_slice()
        })
    }

    /// The directory the unit's sources live in: the plugin directory, else the project root.
    pub fn source_dir(self) -> &'a Path {
        self.plugin
            .map_or(self.project.root.as_path(), |p| p.dir.as_path())
    }

    /// The plugin name, `None` for the project-level unit.
    pub fn plugin_name(self) -> Option<&'a str> {
        self.plugin.map(|p| p.name.as_str())
    }

    /// Validated package resources for this consumer.
    pub fn shared_resources(
        self,
    ) -> impl Iterator<Item = &'a crate::shared_resources::SharedResource> {
        self.project
            .collection
            .iter()
            .flat_map(|collection| &collection.shared_resources)
            .filter(move |resource| {
                self.plugin_name()
                    .is_some_and(|plugin| resource.serves(plugin))
            })
    }

    /// The unit's `Skill`-kind artifacts, in declaration order.
    pub fn skills(self) -> impl Iterator<Item = &'a Artifact> {
        self.artifacts()
            .iter()
            .filter(|a| a.kind == ArtifactKind::Skill)
    }

    pub(crate) fn directory_skill_root(self, owner: &'a Artifact) -> Option<&'a Path> {
        let relative = owner.source_path.strip_prefix(self.source_dir()).ok()?;
        let mut parts = relative.iter();
        if owner.kind == ArtifactKind::Skill
            && parts
                .next()
                .is_some_and(|part| part == ArtifactKind::Skill.as_str())
            && parts.next().is_some()
            && parts.next().is_some_and(|part| part == "SKILL.md")
            && parts.next().is_none()
        {
            owner.source_path.parent()
        } else {
            None
        }
    }

    /// The unit's `Subagent`-kind artifacts, in declaration order.
    pub fn agents(self) -> impl Iterator<Item = &'a Artifact> {
        self.artifacts()
            .iter()
            .filter(|a| a.kind == ArtifactKind::Subagent)
    }
}

impl Project {
    /// Whether `weaft.yaml` set `plugins_dir:` (only the parse gate can create a collection).
    pub fn is_collection(&self) -> bool {
        self.collection.is_some()
    }

    /// The project-level unit, then one unit per plugin, sorted by name. A flat project has one.
    pub fn units(&self) -> Vec<Unit<'_>> {
        let mut units = vec![Unit {
            project: self,
            plugin: None,
        }];
        if let Some(collection) = &self.collection {
            units.extend(collection.plugins.iter().map(|plugin| Unit {
                project: self,
                plugin: Some(plugin),
            }));
        }
        units
    }

    /// The name a flat project uses as its implicit plugin: `plugin.name`, else the project name.
    pub fn implicit_plugin_name(&self) -> &str {
        self.info
            .plugin
            .as_ref()
            .map_or(self.info.name.as_str(), |p| p.name.as_str())
    }
}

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
    pub model_profiles: crate::profiles::ModelProfiles,
    /// Modules whose macros every prose body sees as bare names (ADR-0043). Root manifest only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub template_imports: Vec<crate::template_imports::TemplateImport>,
    /// Package resources declared once for a collection (ADR-0044).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_resources: Vec<crate::shared_resources::SharedResourceDecl>,
    /// Opaque host settings document (C-SOURCE-LAYOUT singleton). Carried verbatim and
    /// emitted by hosts whose `Settings` cell is native (e.g. `.claude/settings.json`).
    #[serde(default)]
    pub settings: Option<yaml_serde::Value>,
    /// MCP server declarations, keyed by server name (C-SOURCE-LAYOUT singleton). Each entry is
    /// opaque; at parse time they are aggregated into one `mcpServers`-enveloped document emitted
    /// by hosts whose `McpServer` cell is native (e.g. claude-code's repo-root `.mcp.json`).
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, yaml_serde::Value>,
    /// Ignore patterns (C-SOURCE-LAYOUT singleton). Emitted to hosts with a native ignore
    /// file; empty means no synthetic ignore artifact is produced.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// Optional plugin identity (C-SOURCE-LAYOUT singleton).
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
/// (C-OPEN-QUESTIONS): only `name` is required; any other key is captured into `extra`.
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

/// Which targets a skill/agent/project supports, plus per-target override blocks.
///
/// `supported` lists target ids. Any other key (e.g. `claude-code:`, `cursor:`) is
/// captured verbatim into `overrides` for the target backend to interpret.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Targets {
    #[serde(default)]
    pub supported: Vec<String>,
    #[serde(flatten)]
    pub overrides: BTreeMap<String, yaml_serde::Value>,
}

impl Targets {
    /// Fetch the raw override block for a given target id, if present.
    pub fn override_for(&self, target_id: &str) -> Option<&yaml_serde::Value> {
        self.overrides.get(target_id)
    }

    /// Resolve a registered host using the project profile, when one is declared.
    pub fn host(&self, id: &str) -> Option<&'static weaft_hosts::capability::HostCapabilities> {
        use weaft_hosts::capability::{self, PI_SUBAGENTS, PI_SUBAGENTS_VERSION};

        if id == "pi"
            && self
                .override_for(id)
                .and_then(|options| options.get("subagents"))
                .and_then(yaml_serde::Value::as_str)
                == Some(PI_SUBAGENTS_VERSION)
        {
            return Some(&PI_SUBAGENTS);
        }
        capability::by_id(id)
    }

    /// Does this list allow `target_id`? An empty list allows every target; which ones a project
    /// builds by default is [`crate::lint::info_hosts`]'s decision.
    pub fn supports(&self, target_id: &str) -> bool {
        self.supported.is_empty() || self.supported.iter().any(|t| t == target_id)
    }
}

fn deserialize_project_targets<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Targets, D::Error> {
    // Treat Pi as a named field so Serde rejects repeated profile declarations.
    #[derive(Deserialize)]
    struct ProjectTargets {
        #[serde(default)]
        supported: Vec<String>,
        #[serde(default, deserialize_with = "deserialize_pi_options")]
        pi: Option<yaml_serde::Value>,
        #[serde(flatten)]
        overrides: BTreeMap<String, yaml_serde::Value>,
    }
    let ProjectTargets {
        supported,
        pi,
        mut overrides,
    } = ProjectTargets::deserialize(d)?;
    if let Some(pi) = pi {
        overrides.insert("pi".to_owned(), pi);
    }
    Ok(Targets {
        supported,
        overrides,
    })
}

fn deserialize_pi_options<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<yaml_serde::Value>, D::Error> {
    use serde::de::Error as _;
    use weaft_hosts::capability::PI_SUBAGENTS_VERSION;

    let pi = yaml_serde::Value::deserialize(d)?;
    let options = pi.as_mapping().ok_or_else(|| {
        D::Error::custom("targets.pi expects a map with an optional subagents profile")
    })?;
    for (key, value) in options {
        if key.as_str() != Some("subagents") {
            return Err(D::Error::custom(format!(
                "unknown targets.pi option {key:?}"
            )));
        }
        if value.as_str() != Some(PI_SUBAGENTS_VERSION) {
            return Err(D::Error::custom(format!(
                "targets.pi.subagents expects `{PI_SUBAGENTS_VERSION}`, got {value:?}"
            )));
        }
    }
    Ok(Some(pi))
}

/// A user-settable parameter declared in `weaft.yaml`, surfaced to templates as
/// `{{ params.<name> }}` and overridable via `--param name=value`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Parameter {
    String {
        #[serde(default)]
        default: Option<String>,
        #[serde(default)]
        description: Option<String>,
    },
    Bool {
        #[serde(default)]
        default: Option<bool>,
        #[serde(default)]
        description: Option<String>,
    },
    Int {
        #[serde(default)]
        default: Option<i64>,
        #[serde(default)]
        description: Option<String>,
    },
}

impl Parameter {
    pub fn description(&self) -> Option<&str> {
        match self {
            Parameter::String { description, .. }
            | Parameter::Bool { description, .. }
            | Parameter::Int { description, .. } => description.as_deref(),
        }
    }
}

/// A single skill: YAML frontmatter metadata + raw (pre-render) Jinja body.
#[derive(Debug, Clone)]
pub struct Skill {
    pub frontmatter: SkillMeta,
    /// Raw Jinja source for the body, exactly as authored (post-frontmatter).
    pub body: String,
    /// Absolute path to the source `.md` file.
    pub source_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillMeta {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub targets: Targets,
}

/// A single subagent: YAML frontmatter metadata + raw (pre-render) Jinja body.
#[derive(Debug, Clone)]
pub struct Agent {
    pub frontmatter: AgentMeta,
    pub body: String,
    pub source_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentMeta {
    pub name: String,
    pub description: String,
    /// Tool allowlist (Claude Code). Hosts without `agent_supports_tools` ignore it.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Preferred model, e.g. `"inherit"` or a model id.
    #[serde(default)]
    pub model: Option<String>,
    /// Cursor-style read-only restriction. Claude Code maps it to a partial tool denylist.
    #[serde(default)]
    pub readonly: Option<bool>,
    #[serde(default)]
    pub is_background: Option<bool>,
    #[serde(default)]
    pub targets: Targets,
}

/// The `frontmatter.fields` key under which [`Artifact::from_singleton`] packs a manifest
/// singleton's opaque value. Keeping it nested under one key (rather than flattening the blob
/// into structural frontmatter) is what lets the `serialize` stage read the whole singleton
/// document back verbatim. Every stage that reads a synthesized singleton must use this same
/// constant so map/serialize stay in lockstep with parse.
pub const SINGLETON_KEY: &str = "__singleton";

/// A kind-tagged artifact: the v2 unit of compilation. One `Artifact` type covers all nine
/// [`ArtifactKind`] variants; per-kind richness lives in the opaque frontmatter `fields`.
#[derive(Debug, Clone)]
pub struct Artifact {
    pub kind: ArtifactKind,
    pub frontmatter: ArtifactMeta,
    /// Raw Jinja source for the body, exactly as authored (post-frontmatter). Empty for
    /// singleton config artifacts whose payload lives entirely in the frontmatter.
    pub body: String,
    /// Absolute path to the source `.md` file (synthetic singletons use a sentinel path).
    pub source_path: PathBuf,
}

impl Artifact {
    /// Synthesize a singleton config artifact (settings / mcp / plugin / ignore) from a manifest
    /// declaration. The opaque `value` is packed verbatim under [`SINGLETON_KEY`] in
    /// `frontmatter.fields` — deliberately *not* flattened into structural frontmatter, so the
    /// whole blob round-trips to the `serialize` stage as one document. The body is empty (a
    /// singleton carries its payload entirely in frontmatter) and `source_path` is a synthetic
    /// `<manifest:{name}>` sentinel so diagnostics can tell it apart from a file-backed artifact.
    #[must_use]
    pub fn from_singleton(kind: ArtifactKind, name: &str, value: yaml_serde::Value) -> Self {
        let mut fields = BTreeMap::new();
        fields.insert(SINGLETON_KEY.to_string(), value);
        Artifact {
            kind,
            frontmatter: ArtifactMeta {
                name: name.to_string(),
                description: String::new(),
                targets: Targets::default(),
                kind_override: None,
                when: None,
                fields,
            },
            body: String::new(),
            source_path: PathBuf::from(format!("<manifest:{name}>")),
        }
    }

    /// A singleton read from a source file (`hooks/hooks.json`): packed like
    /// [`Artifact::from_singleton`], but located at its real `source_path`.
    #[must_use]
    pub fn from_file_singleton(
        kind: ArtifactKind,
        name: &str,
        value: yaml_serde::Value,
        source_path: PathBuf,
    ) -> Self {
        Artifact {
            source_path,
            ..Self::from_singleton(kind, name, value)
        }
    }
}

/// Generic frontmatter common to every artifact kind.
///
/// The structural `name`/`description` and the per-target `targets` override blocks are named
/// fields; everything else an author writes top-level lands in the flattened `fields` map.
/// Keeping `targets` *named* (not folded into `fields`) is what lets skill fields
/// authored under `targets.<host>` stay reachable via [`Targets::override_for`], exactly as
/// in v1, while subagent fields authored top-level land in `fields`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactMeta {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub targets: Targets,
    /// Per-artifact kind override (C-SOURCE-LAYOUT): a `kind:` frontmatter key lets a file in
    /// one folder declare a different kind. Read from the `kind` key, kept out of `fields`.
    #[serde(default, rename = "kind")]
    pub kind_override: Option<ArtifactKind>,
    /// Compiler-only host and parameter condition.
    #[serde(
        default,
        deserialize_with = "deserialize_when",
        skip_serializing_if = "Option::is_none"
    )]
    pub when: Option<String>,
    /// Every top-level frontmatter key that is not structural (`name`/`description`/`targets`/
    /// `kind`/`when`). This is the `FieldSource::TopLevel` read site for the `map` stage.
    #[serde(flatten)]
    pub fields: BTreeMap<String, yaml_serde::Value>,
}

fn deserialize_when<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    match yaml_serde::Value::deserialize(deserializer)? {
        yaml_serde::Value::String(expression) => Ok(Some(expression)),
        _ => Err(serde::de::Error::custom(
            "`when` must be a YAML string containing an expression",
        )),
    }
}

impl ArtifactMeta {
    /// Lift a v1 [`SkillMeta`] into generic frontmatter. Skill fields live under `targets`,
    /// so `fields` stays empty.
    #[must_use]
    pub fn from_skill_meta(meta: SkillMeta) -> Self {
        ArtifactMeta {
            name: meta.name,
            description: meta.description,
            targets: meta.targets,
            kind_override: None,
            when: None,
            fields: BTreeMap::new(),
        }
    }

    /// Lift a v1 [`AgentMeta`] into generic frontmatter, packing the subagent top-level
    /// fields into `fields` so they round-trip back through [`ArtifactMeta::to_agent_meta`].
    #[must_use]
    pub fn from_agent_meta(meta: AgentMeta) -> Self {
        let mut fields = BTreeMap::new();
        insert_field(&mut fields, "tools", &meta.tools);
        insert_field(&mut fields, "model", &meta.model);
        insert_field(&mut fields, "readonly", &meta.readonly);
        insert_field(&mut fields, "is_background", &meta.is_background);
        ArtifactMeta {
            name: meta.name,
            description: meta.description,
            targets: meta.targets,
            kind_override: None,
            when: None,
            fields,
        }
    }

    /// Reconstruct the v1 [`SkillMeta`] view (structural fields only).
    #[must_use]
    pub fn to_skill_meta(&self) -> SkillMeta {
        SkillMeta {
            name: self.name.clone(),
            description: self.description.clone(),
            targets: self.targets.clone(),
        }
    }

    /// Reconstruct the v1 [`AgentMeta`] view by deserializing the structural fields plus the
    /// flattened top-level `fields` through serde — reusing serde's exact `#[serde(default)]`
    /// behavior so the round-trip is lossless and the v1 emit output is byte-identical.
    #[must_use]
    pub fn to_agent_meta(&self) -> AgentMeta {
        let value = yaml_serde::to_value(self).expect("ArtifactMeta serializes to a YAML mapping");
        yaml_serde::from_value(value)
            .expect("ArtifactMeta mapping deserializes back into AgentMeta")
    }
}

/// Insert a serializable subagent field into the opaque `fields` map under `key`. The value
/// is stored even when defaulted, so the `to_agent_meta` round-trip is faithful.
fn insert_field<T: Serialize>(
    fields: &mut BTreeMap<String, yaml_serde::Value>,
    key: &str,
    value: &T,
) {
    let yaml = yaml_serde::to_value(value).expect("subagent field serializes to YAML");
    fields.insert(key.to_string(), yaml);
}

#[cfg(test)]
#[path = "ir_artifact_ir_tests.rs"]
mod artifact_ir_tests;

#[cfg(test)]
#[path = "ir_singleton_ir_tests.rs"]
mod singleton_ir_tests;

#[cfg(test)]
#[path = "ir_unit_tests.rs"]
mod unit_tests;
