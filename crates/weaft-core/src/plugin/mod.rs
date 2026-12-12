//! Plugin collections built as per-host packages (ADR-0012 as amended by ADR-0013).
//!
//! Everything here sits behind the `unstable-plugin-packages` cargo feature. Logic branches on
//! [`PLUGIN_PACKAGES`] (or on a collection existing, which only the parse gate can create) rather
//! than on `#[cfg]`, so a default build still compiles and lints every branch.

/// Whether this build accepts `plugins_dir:`. A default build rejects it at parse time.
pub const PLUGIN_PACKAGES: bool = cfg!(feature = "unstable-plugin-packages");

use crate::ir::{Artifact, Parameter, ProjectInfo};
use serde::Deserialize;
use std::collections::BTreeMap;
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
}

/// `plugin.yaml`. There is no `name` key (the directory names the plugin) and no `settings`
/// key (settings come from `weaft.yaml` only, ADR-0013 item 9).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub targets: Option<PluginTargets>,
    /// Present (even empty) replaces the project's servers; absent inherits them.
    #[serde(default)]
    pub mcp_servers: Option<BTreeMap<String, serde_yaml_ng::Value>>,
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
}

/// `targets:` in `plugin.yaml`: a non-empty list narrows the project's hosts.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginTargets {
    #[serde(default)]
    pub supported: Vec<String>,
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
}

/// The marketplace owner.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    pub name: String,
    #[serde(default)]
    pub email: Option<String>,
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
                serde_yaml_ng::from_str::<PluginManifest>(bad).is_err(),
                "must reject:\n{bad}"
            );
        }
        let full = "description: d\nversion: 1.0.0\ntargets:\n  supported: [claude-code]\n\
                    mcp_servers: {}\nparameters:\n  tone:\n    type: string\n    default: x\n\
                    author:\n  name: a\n  email: a@example.com\n  url: https://example.com\n\
                    homepage: https://example.com/h\nrepository: https://example.com/r.git\n\
                    license: MIT\nkeywords: [k1, k2]\n";
        let m: PluginManifest = serde_yaml_ng::from_str(full).expect("full manifest parses");
        assert_eq!(m.keywords, ["k1", "k2"]);
        assert!(m.mcp_servers.is_some_and(|s| s.is_empty()));
        assert_eq!(m.author.map(|a| a.name).as_deref(), Some("a"));

        let empty: PluginManifest = serde_yaml_ng::from_str("{}").unwrap();
        assert!(empty.mcp_servers.is_none() && empty.targets.is_none());
    }

    #[test]
    fn marketplace_requires_name_and_owner_name() {
        assert!(serde_yaml_ng::from_str::<Marketplace>("name: m\nowner:\n  name: o\n").is_ok());
        assert!(serde_yaml_ng::from_str::<Marketplace>("name: m\n").is_err());
        assert!(serde_yaml_ng::from_str::<Marketplace>("name: m\nowner: {email: e}\n").is_err());
        assert!(
            serde_yaml_ng::from_str::<Marketplace>("name: m\nowner: {name: o}\nextra: 1\n")
                .is_err()
        );
    }
}
