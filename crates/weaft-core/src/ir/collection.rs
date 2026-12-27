//! Plugin collections: the plain data a `plugins_dir:` project loads into.

use super::artifact::Artifact;
use super::manifest::ProjectInfo;
use super::parameter::Parameter;
use super::root_files::RootFiles;
use super::shared_resource::SharedResource;
use super::user_config::UserConfigOption;
use serde::de::Visitor;
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// The relative root directory of a plugin's package under `dist/<host>/` (ADR-0013 item 1).
#[must_use]
pub fn package_root(plugin: &str) -> PathBuf {
    PathBuf::from("plugins").join(plugin)
}

/// A project whose `weaft.yaml` sets `plugins_dir:`: every subdirectory of `plugins_dir` is a
/// plugin, and each compiles to its own per-host package.
#[derive(Debug, Clone)]
pub struct Collection {
    /// `plugins_dir`, resolved against the project root.
    pub plugins_dir: PathBuf,
    /// The typed `marketplace:` block; required to write an index (ADR-0013 item 11).
    pub marketplace: Option<Marketplace>,
    /// Every plugin, sorted by name.
    pub plugins: Vec<Plugin>,
    /// Validated package resources in manifest order.
    pub shared_resources: Vec<SharedResource>,
}

/// One plugin of a [`Collection`].
#[derive(Debug, Clone)]
pub struct Plugin {
    /// Directory name; kebab-case (ADR-0013 item 5).
    pub name: String,
    /// The plugin's source directory.
    pub dir: PathBuf,
    /// The parsed `plugin.yaml` (all defaults when the file is absent).
    pub manifest: PluginManifest,
    /// Effective project info: the project's, narrowed and extended by `plugin.yaml`.
    pub info: ProjectInfo,
    /// File-backed artifacts under the plugin directory.
    pub artifacts: Vec<Artifact>,
    /// Flat `skills/x.md` files hidden by a sibling `skills/x/SKILL.md`.
    pub shadowed_skills: Vec<PathBuf>,
    /// Authored root files and icon discovered before command filtering.
    pub root_files: RootFiles,
}

/// `plugin.yaml`. There is no `name` key (the directory names the plugin) and no `settings`
/// key (settings come from `weaft.yaml` only, ADR-0013 item 9).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub display_name: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub category: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub documentation_url: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub support_url: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub privacy_policy_url: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub terms_of_service_url: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub targets: Option<PluginTargets>,
    /// Present (even empty) replaces the project's servers; absent inherits them.
    #[serde(default)]
    pub mcp_servers: Option<BTreeMap<String, yaml_serde::Value>>,
    /// Options configured by plugin users at runtime.
    #[serde(default)]
    pub user_config: BTreeMap<String, UserConfigOption>,
    #[serde(default)]
    pub parameters: BTreeMap<String, Parameter>,
    #[serde(default)]
    pub author: Option<Author>,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Optional Claude runtime dependencies, as names or qualified names.
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// Exact plugin-relative names of Markdown artifacts and companions with literal content.
    #[serde(default, deserialize_with = "metadata_list")]
    pub literal_markdown: Vec<String>,
    #[serde(default)]
    pub package_files: Vec<PackageFileDecl>,
    #[serde(default)]
    pub native_hooks: BTreeMap<String, Vec<NativeHookDecl>>,
    #[serde(default)]
    pub marketplace_entry: Option<ClaudeMarketplaceEntry>,
}

/// Listing overrides for the generated Claude Code marketplace entry.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaudeMarketplaceEntry {
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub display_name: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub category: Option<String>,
    #[serde(default)]
    pub author: Option<Author>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub homepage: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub repository: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub license: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_list")]
    pub keywords: Option<Vec<String>>,
    #[serde(default, deserialize_with = "optional_metadata_list")]
    pub tags: Option<Vec<String>>,
    /// Components belong to the generated plugin and never appear on the entry.
    pub strict: Option<bool>,
    pub default_enabled: Option<bool>,
}

/// Native hook source and its registered package-relative destination.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeHookDecl {
    pub from: String,
    pub path: String,
}

/// A literal source file at the same path in selected host packages.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageFileDecl {
    pub path: String,
    pub targets: Vec<String>,
    #[serde(default)]
    pub executable: bool,
}

pub(crate) fn marks_literal_markdown(root: &Path, marked: &[String], source: &Path) -> bool {
    source
        .strip_prefix(root)
        .is_ok_and(|relative| marked.iter().any(|path| Path::new(path) == relative))
}

/// `targets:` in `plugin.yaml`: a non-empty list narrows the project's hosts.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginTargets {
    #[serde(default)]
    pub supported: Vec<String>,
    #[serde(default)]
    pub codex: Option<CodexPluginTarget>,
    #[serde(default, rename = "claude-code")]
    pub claude_code: Option<ClaudePluginTarget>,
}

/// Native Claude plugin settings.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaudePluginTarget {
    pub types: Option<String>,
}

/// Native Codex plugin settings.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodexPluginTarget {
    #[serde(default)]
    pub interface: Option<CodexInterface>,
    /// Emit this plugin's own MCP declarations in its Codex package.
    #[serde(default)]
    pub mcp_servers: bool,
}

/// Authored listing fields in the Codex Legacy plugin manifest.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodexInterface {
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub short_description: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub long_description: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub developer_name: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub category: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_list")]
    pub capabilities: Option<Vec<String>>,
    #[serde(default, deserialize_with = "optional_metadata_list")]
    pub default_prompt: Option<Vec<String>>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub website_url: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub brand_color: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub logo: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub composer_icon: Option<String>,
}

/// A plugin's author, as written to host manifests.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub name: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

/// `marketplace:` in `weaft.yaml` (collection mode only).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marketplace {
    pub name: String,
    pub owner: Owner,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "optional_metadata_string")]
    pub version: Option<String>,
}

/// The marketplace owner.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    pub name: String,
    #[serde(default)]
    pub email: Option<String>,
}

// Reading a YAML scalar as String directly also accepts numeric and boolean scalars.
pub(super) struct MetadataString(pub(super) String);

impl<'de> Deserialize<'de> for MetadataString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StringVisitor;

        impl Visitor<'_> for StringVisitor {
            type Value = MetadataString;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a string")
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(MetadataString(value.to_owned()))
            }
        }

        deserializer.deserialize_any(StringVisitor)
    }
}

fn optional_metadata_string<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Option::<MetadataString>::deserialize(deserializer).map(|value| value.map(|text| text.0))
}

fn optional_metadata_list<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<String>>, D::Error> {
    Option::<Vec<MetadataString>>::deserialize(deserializer)
        .map(|values| values.map(|list| list.into_iter().map(|text| text.0).collect()))
}

fn metadata_list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    Vec::<MetadataString>::deserialize(deserializer)
        .map(|values| values.into_iter().map(|text| text.0).collect())
}

#[cfg(test)]
#[path = "collection_tests.rs"]
mod tests;
