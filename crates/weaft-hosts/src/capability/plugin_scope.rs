//! Plugin-scope capability cells and per-host package metadata (ADR-0013 items 2–3).

use crate::capability::Layout;
use crate::kind::ArtifactKind;

/// How a host handles an artifact kind inside a plugin package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginDisposition {
    /// Emitted inside the plugin package at `PluginCell.layout` (relative to the package root).
    Native,
    /// Emitted only when explicitly selected in the owning plugin's manifest.
    NativeOptIn,
    /// Emitted inside the plugin package using another kind's plugin layout and cell.
    Fold { into: ArtifactKind },
    /// Folded into a standalone reference document in the package.
    ReferenceFile,
    /// Consumed by a host's code-plugin generator rather than written as a standalone file.
    Inline,
    /// Written at the host's project-scope layout outside any plugin package.
    Project,
    /// Not emitted for this host in package mode.
    Drop,
}

/// Plugin-scope capability cell attached to each `(host, kind)` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginCell {
    pub disposition: PluginDisposition,
    pub layout: Layout,
    pub namespaced: bool,
    pub pending: bool,
}

impl PluginCell {
    const EMPTY_LAYOUT: Layout = Layout {
        path_template: "",
        merge: false,
    };

    /// Dropped in package mode.
    pub const DROP: Self = Self {
        disposition: PluginDisposition::Drop,
        layout: Self::EMPTY_LAYOUT,
        namespaced: false,
        pending: false,
    };

    /// Written at project scope outside any package.
    pub const PROJECT: Self = Self {
        disposition: PluginDisposition::Project,
        layout: Self::EMPTY_LAYOUT,
        namespaced: false,
        pending: false,
    };

    /// Dropped while the host's plugin API is unshipped (ADR-0013 item 8).
    pub const PENDING: Self = Self {
        disposition: PluginDisposition::Drop,
        layout: Self::EMPTY_LAYOUT,
        namespaced: false,
        pending: true,
    };

    /// Consumed by a code-plugin generator (no standalone file written).
    pub const INLINE: Self = Self {
        disposition: PluginDisposition::Inline,
        layout: Self::EMPTY_LAYOUT,
        namespaced: false,
        pending: false,
    };

    /// Emitted inside the plugin package at `path_template` (relative to the package root).
    #[must_use]
    pub const fn native(path_template: &'static str, namespaced: bool) -> Self {
        Self {
            disposition: PluginDisposition::Native,
            layout: Layout {
                path_template,
                merge: false,
            },
            namespaced,
            pending: false,
        }
    }

    /// Folded into another kind's plugin-scope cell inside the package.
    #[must_use]
    pub const fn fold(into: ArtifactKind) -> Self {
        Self {
            disposition: PluginDisposition::Fold { into },
            layout: Self::EMPTY_LAYOUT,
            namespaced: false,
            pending: false,
        }
    }

    /// Folded into a non-merging reference file at a package-relative path.
    #[must_use]
    pub const fn reference_file(path_template: &'static str) -> Self {
        Self {
            disposition: PluginDisposition::ReferenceFile,
            ..Self::native(path_template, false)
        }
    }
}

/// Host-wide package manifest and marketplace index paths (relative to the host/package roots).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageSpec {
    pub manifest_path: Option<&'static str>,
    pub index_path: Option<&'static str>,
    /// Package-relative path with `{ext}` replaced by the lowercased icon extension.
    pub icon_path: Option<&'static str>,
    /// Whether scripts, shared files, references and README ship at the package root.
    pub plugin_files: bool,
    /// Extra package paths the host discovers without an explicit registration.
    pub discovery_paths: &'static [&'static str],
    /// Whether the host discovers `.js` files in the package's `workflows/` directory.
    pub workflows: bool,
}

impl PackageSpec {
    #[must_use]
    pub const fn new(
        manifest_path: Option<&'static str>,
        index_path: Option<&'static str>,
        icon_path: Option<&'static str>,
        plugin_files: bool,
    ) -> Self {
        Self {
            manifest_path,
            index_path,
            icon_path,
            plugin_files,
            discovery_paths: &[],
            workflows: false,
        }
    }

    #[must_use]
    pub const fn with_discovery_paths(mut self, paths: &'static [&'static str]) -> Self {
        self.discovery_paths = paths;
        self
    }
}

impl crate::capability::HostCapabilities {
    /// Whether the host folds plugin subagents into reference files instead of native agents.
    #[must_use]
    pub fn has_reference_roles(&self) -> bool {
        self.kinds.get(ArtifactKind::Subagent).plugin.disposition
            == PluginDisposition::ReferenceFile
    }
}

#[cfg(test)]
#[path = "plugin_scope_tests.rs"]
#[expect(
    clippy::too_many_lines,
    reason = "the pinned package matrix enumerates the expected fields independently"
)]
mod tests;
