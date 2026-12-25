//! Package inputs handed to a backend: the plugin's files, manifest and inline artifacts.

use std::path::PathBuf;
use weaft_core::pipeline::map::MappedFields;
use weaft_core::plugin::PluginManifest;
use weaft_hosts::kind::ArtifactKind;

/// An artifact whose plugin-scope placement is `Inline` (embedded in a generated code plugin
/// rather than written as a standalone file).
#[derive(Debug, Clone)]
pub struct InlineArtifact {
    pub kind: ArtifactKind,
    pub name: String,
    pub description: String,
    pub body: String,
    pub fields: MappedFields,
}

/// One plugin's compiled package contents for a single host.
#[derive(Debug)]
pub struct PluginPackage<'a> {
    pub name: &'a str,
    pub manifest: &'a PluginManifest,
    /// Relative paths of this plugin's `Package`-placement files on this host.
    pub files: Vec<PathBuf>,
    /// Host-relative destination of the selected icon, also present in `files`.
    pub icon_path: Option<PathBuf>,
    /// This plugin's `Inline`-placement artifacts on this host.
    pub inline: Vec<InlineArtifact>,
}

impl PluginPackage<'_> {
    /// True when the plugin has neither package-scoped files nor inline artifacts on this host.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inline.is_empty()
            && self
                .files
                .iter()
                .all(|path| Some(path) == self.icon_path.as_ref())
    }
}
