//! Plugin collections built as per-host packages (ADR-0012 as amended by ADR-0013).

/// The relative root directory of a plugin's package under `dist/<host>/` (ADR-0013 item 1).
#[must_use]
pub fn package_root(plugin: &str) -> PathBuf {
    PathBuf::from("plugins").join(plugin)
}

pub mod diags;
pub mod discover;
pub mod files;
mod merge;

pub use discover::{is_kebab_name, validate_plugin_name};

use crate::ir::{Artifact, Parameter, ProjectInfo};
use serde::de::Visitor;
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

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
    pub shared_resources: Vec<crate::shared_resources::SharedResource>,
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
    pub root_files: files::RootFiles,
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
}

/// `targets:` in `plugin.yaml`: a non-empty list narrows the project's hosts.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginTargets {
    #[serde(default)]
    pub supported: Vec<String>,
    #[serde(default)]
    pub codex: Option<CodexPluginTarget>,
}

/// Native Codex plugin settings.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodexPluginTarget {
    #[serde(default)]
    pub interface: Option<CodexInterface>,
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
struct MetadataString(String);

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

/// Builders for hand-assembled collections in unit tests.
#[cfg(test)]
pub(crate) mod test_support {
    use super::{Collection, Plugin, PluginManifest};
    use crate::diag::WeftError;
    use crate::ir::{Artifact, Project, ProjectInfo};
    use crate::parse::load_project;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// A temp project tree, removed on drop.
    pub(crate) struct Tree(PathBuf);

    impl Tree {
        /// A project named `d` with `manifest_tail` appended to its `weaft.yaml`.
        pub(crate) fn new(tag: &str, manifest_tail: &str) -> Self {
            let root = std::env::temp_dir()
                .join(format!("weaft-plugin-tree-{tag}-{}", std::process::id()));
            drop(fs::remove_dir_all(&root));
            fs::create_dir_all(&root).unwrap();
            let tree = Self(root);
            tree.file(
                "weaft.yaml",
                &format!("name: d\nversion: 0.1.0\n{manifest_tail}"),
            );
            tree
        }

        /// The default collection: `plugins_dir: plugins` plus `manifest_tail`.
        pub(crate) fn collection(tag: &str, manifest_tail: &str) -> Self {
            Self::new(tag, &format!("plugins_dir: plugins\n{manifest_tail}"))
        }

        pub(crate) fn root(&self) -> &Path {
            &self.0
        }

        pub(crate) fn file(&self, rel: &str, contents: &str) -> &Self {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
            self
        }

        pub(crate) fn dir(&self, rel: &str) -> &Self {
            fs::create_dir_all(self.0.join(rel)).unwrap();
            self
        }

        /// A prose file with valid frontmatter named after its stem.
        pub(crate) fn prose(&self, rel: &str) -> &Self {
            let stem = Path::new(rel).file_stem().unwrap().to_str().unwrap();
            let stem = if stem == "SKILL" {
                Path::new(rel)
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|s| s.to_str())
                    .unwrap()
            } else {
                stem
            };
            self.file(
                rel,
                &format!("---\nname: {stem}\ndescription: About {stem}.\n---\nBody of {stem}.\n"),
            )
        }

        pub(crate) fn load(&self) -> Result<Project, WeftError> {
            load_project(&self.0)
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            drop(fs::remove_dir_all(&self.0));
        }
    }

    /// A prose artifact with `frontmatter` YAML (beyond `name`/`description`) and `body`.
    pub(crate) fn prose(
        kind: weaft_hosts::kind::ArtifactKind,
        name: &str,
        frontmatter: &str,
        body: &str,
    ) -> Artifact {
        Artifact {
            kind,
            frontmatter: yaml_serde::from_str(&format!(
                "name: {name}\ndescription: {name} description\n{frontmatter}"
            ))
            .expect("valid fixture frontmatter"),
            body: body.to_owned(),
            source_path: format!("{name}.md").into(),
        }
    }

    /// A collection rooted at `root` with `plugins_dir: plugins` and the given plugins, each with a
    /// default `plugin.yaml` and the project's info minus the project-only singletons.
    pub(crate) fn collection_project(root: &Path, plugins: &[(&str, Vec<Artifact>)]) -> Project {
        let info: ProjectInfo =
            yaml_serde::from_str("name: fx\nversion: 0.1.0\nplugins_dir: plugins\n")
                .expect("valid fixture manifest");
        let mut plugins: Vec<Plugin> = plugins
            .iter()
            .map(|(name, artifacts)| Plugin {
                name: (*name).to_owned(),
                dir: root.join("plugins").join(name),
                manifest: PluginManifest::default(),
                info: ProjectInfo {
                    settings: None,
                    ignore: Vec::new(),
                    plugin: None,
                    ..info.clone()
                },
                artifacts: artifacts.clone(),
                shadowed_skills: Vec::new(),
                root_files: Default::default(),
            })
            .collect();
        plugins.sort_by(|a, b| a.name.cmp(&b.name));
        Project {
            info,
            artifacts: Vec::new(),
            root: root.to_path_buf(),
            collection: Some(Collection {
                plugins_dir: root.join("plugins"),
                marketplace: None,
                shared_resources: Vec::new(),
                plugins,
            }),
            warnings: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_manifest_rejects_unknown_keys() {
        for bad in [
            "settings: {a: 1}\n",
            "name: x\n",
            "author:\n  name: a\n  twitter: b\n",
        ] {
            assert!(
                yaml_serde::from_str::<PluginManifest>(bad).is_err(),
                "must reject:\n{bad}"
            );
        }
        let full = "description: d\nversion: 1.0.0\ntargets:\n  supported: [claude-code]\n\
                    mcp_servers: {}\nparameters:\n  tone:\n    type: string\n    default: x\n\
                    author:\n  name: a\n  email: a@example.com\n  url: https://example.com\n\
                    homepage: https://example.com/h\nrepository: https://example.com/r.git\n\
                    license: MIT\nkeywords: [k1, k2]\n";
        let m: PluginManifest = yaml_serde::from_str(full).expect("full manifest parses");
        assert_eq!(m.keywords, ["k1", "k2"]);
        assert!(m.mcp_servers.is_some_and(|s| s.is_empty()));
        assert_eq!(m.author.map(|a| a.name).as_deref(), Some("a"));

        let empty: PluginManifest = yaml_serde::from_str("{}").unwrap();
        assert!(empty.mcp_servers.is_none() && empty.targets.is_none());
    }

    #[test]
    fn marketplace_requires_name_and_owner_name() {
        assert!(yaml_serde::from_str::<Marketplace>("name: m\nowner:\n  name: o\n").is_ok());
        assert!(yaml_serde::from_str::<Marketplace>("name: m\n").is_err());
        assert!(yaml_serde::from_str::<Marketplace>("name: m\nowner: {email: e}\n").is_err());
        assert!(
            yaml_serde::from_str::<Marketplace>("name: m\nowner: {name: o}\nextra: 1\n").is_err()
        );
    }
}
