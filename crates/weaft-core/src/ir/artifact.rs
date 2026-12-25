use super::targets::Targets;
use crate::diag::{WeftError, known_targets_help};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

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

/// The `frontmatter.fields` key holding a singleton's opaque value, so the `serialize` stage
/// reads the whole document back verbatim. Every stage that reads a singleton uses this key.
pub const SINGLETON_KEY: &str = "__singleton";

/// A kind-tagged artifact, the unit of compilation. One `Artifact` type covers all nine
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
    /// A singleton config artifact (settings / mcp / plugin / ignore) from a manifest declaration.
    /// The value stays packed under [`SINGLETON_KEY`], and `source_path` is a `<manifest:{name}>`
    /// sentinel so diagnostics can tell it from a file-backed artifact.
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

/// Frontmatter common to every artifact kind; non-structural top-level keys land in `fields`.
/// `targets` stays a named field so overrides under `targets.<host>` remain reachable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactMeta {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub targets: Targets,
    /// Per-artifact kind override (ADR-0004): a `kind:` frontmatter key lets a file in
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
    /// Lift a [`SkillMeta`] into generic frontmatter. Skill fields live under `targets`,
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

    /// Lift an [`AgentMeta`] into generic frontmatter, packing the subagent top-level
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

    /// Reconstruct the [`SkillMeta`] view (structural fields only).
    #[must_use]
    pub fn to_skill_meta(&self) -> SkillMeta {
        SkillMeta {
            name: self.name.clone(),
            description: self.description.clone(),
            targets: self.targets.clone(),
        }
    }

    /// Reconstruct the [`AgentMeta`] view through serde, so `#[serde(default)]` applies exactly
    /// and the round-trip is lossless.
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

// Defined here because `diag` sits below the artifact types.
impl WeftError {
    /// Like [`Self::unknown_target`], for an id declared in an artifact's own `targets.supported`.
    #[must_use]
    pub fn unknown_artifact_target(id: impl Into<String>, artifact: &Artifact) -> Self {
        WeftError::UnknownArtifactTarget {
            id: id.into(),
            kind: artifact.kind.serde_name(),
            name: artifact.frontmatter.name.clone(),
            help: known_targets_help(),
        }
    }
}

#[cfg(test)]
#[path = "artifact_ir_tests.rs"]
mod artifact_ir_tests;

#[cfg(test)]
#[path = "singleton_ir_tests.rs"]
mod singleton_ir_tests;
