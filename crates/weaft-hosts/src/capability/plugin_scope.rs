//! Plugin-scope capability cells and per-host package metadata (ADR-0013 items 2–3).

use crate::capability::Layout;
use crate::kind::ArtifactKind;

/// How a host handles an artifact kind inside a plugin package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginDisposition {
    /// Emitted inside the plugin package at `PluginCell.layout` (relative to the package root).
    Native,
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
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::too_many_lines,
    reason = "the pinned package matrix enumerates the expected fields independently"
)]
mod tests {
    use super::*;
    use crate::capability::{self, Disposition};

    #[test]
    fn package_specs_match_adr_0013() {
        struct ExpectedPackage {
            manifest: Option<&'static str>,
            index: Option<&'static str>,
            icon: Option<&'static str>,
            plugin_files: bool,
        }

        let expected_packages = [
            (
                "claude-code",
                Some(ExpectedPackage {
                    manifest: Some(".claude-plugin/plugin.json"),
                    index: Some(".claude-plugin/marketplace.json"),
                    icon: Some(".claude-plugin/icon.{ext}"),
                    plugin_files: true,
                }),
            ),
            (
                "cursor",
                Some(ExpectedPackage {
                    manifest: Some(".cursor-plugin/plugin.json"),
                    index: Some(".cursor-plugin/marketplace.json"),
                    icon: None,
                    plugin_files: false,
                }),
            ),
            ("agents-md", None),
            (
                "opencode",
                Some(ExpectedPackage {
                    manifest: None,
                    index: None,
                    icon: None,
                    plugin_files: false,
                }),
            ),
            (
                "codex",
                Some(ExpectedPackage {
                    manifest: Some(".codex-plugin/plugin.json"),
                    index: Some(".agents/plugins/marketplace.json"),
                    icon: None,
                    plugin_files: true,
                }),
            ),
            ("antigravity", None),
            ("pi", None),
        ];

        assert_eq!(capability::all().len(), expected_packages.len());
        for (id, expected) in expected_packages {
            let host = capability::by_id(id).unwrap_or_else(|| panic!("missing host {id}"));
            assert_eq!(
                host.package.is_some(),
                expected.is_some(),
                "{id} package availability"
            );
            if let (Some(package), Some(expected)) = (host.package, expected) {
                assert_eq!(
                    package.manifest_path, expected.manifest,
                    "{id} manifest path"
                );
                assert_eq!(package.index_path, expected.index, "{id} index path");
                assert_eq!(package.icon_path, expected.icon, "{id} icon path");
                assert_eq!(
                    package.plugin_files, expected.plugin_files,
                    "{id} plugin root files"
                );
            }
        }
    }

    // BEGIN D13 MATRIX TEST
    #[test]
    fn plugin_scope_cells_match_adr_0013_and_0019() {
        let expected_cell = |host_id: &str, kind: ArtifactKind| -> PluginCell {
            use ArtifactKind as K;
            match (host_id, kind) {
                ("claude-code", K::Instruction | K::Settings)
                | ("agents-md", K::Instruction | K::Skill)
                | ("codex", K::Instruction) => PluginCell::PROJECT,
                ("codex", K::Subagent) => PluginCell::reference_file("roles/{name}.md"),
                ("claude-code" | "codex", K::Skill) => {
                    PluginCell::native("skills/{name}/SKILL.md", true)
                },
                ("claude-code", K::Subagent) => PluginCell::native("agents/{name}.md", true),
                ("claude-code", K::McpServer) => PluginCell::native(".mcp.json", true),
                ("claude-code" | "codex", K::Hook) => PluginCell::native("hooks/hooks.json", true),
                ("cursor", K::Skill) => PluginCell::native("rules/{name}.mdc", false),
                ("cursor", K::Subagent) => PluginCell::native("agents/{name}.md", false),
                ("opencode", K::Skill | K::Subagent) => PluginCell::INLINE,
                _ => PluginCell::DROP,
            }
        };

        for host in capability::all()
            .iter()
            .copied()
            .chain([&capability::PI_SUBAGENTS])
        {
            for kind in ArtifactKind::all() {
                let actual = host.kinds.get(*kind).plugin;
                let expected = expected_cell(host.id, *kind);
                assert_eq!(
                    actual, expected,
                    "{} {kind:?} plugin cell mismatch",
                    host.id
                );
            }
        }
    }

    fn assert_package_layout(host_id: &str, kind: ArtifactKind, plugin: PluginCell) {
        let tpl = plugin.layout.path_template;
        assert!(
            !tpl.is_empty(),
            "{host_id} {kind:?}: package cell needs non-empty path_template"
        );
        assert!(
            !tpl.starts_with('/') && !tpl.starts_with('\\') && !tpl.contains(':'),
            "{host_id} {kind:?}: package path_template `{tpl}` must be relative"
        );
        assert!(
            !tpl.split(['/', '\\']).any(|component| component == ".."),
            "{host_id} {kind:?}: package path_template `{tpl}` must not contain `..`"
        );
        assert!(
            !tpl.starts_with("plugins/"),
            "{host_id} {kind:?}: package path_template `{tpl}` must not start with `plugins/`"
        );
        assert!(
            !plugin.layout.merge,
            "{host_id} {kind:?}: package cell must not merge"
        );
    }

    fn is_packaged_disposition(disp: PluginDisposition) -> bool {
        matches!(
            disp,
            PluginDisposition::Native
                | PluginDisposition::Fold { .. }
                | PluginDisposition::ReferenceFile
                | PluginDisposition::Inline
        )
    }

    // END D13 MATRIX TEST

    #[test]
    fn reference_file_has_relative_non_merging_package_layout() {
        let plugin = PluginCell::reference_file("roles/{name}.md");
        assert_eq!(plugin.disposition, PluginDisposition::ReferenceFile);
        assert_eq!(plugin.layout.path_template, "roles/{name}.md");
        assert!(!plugin.pending);
        let mut host = capability::CODEX;
        host.kinds.0[ArtifactKind::Subagent.index()].plugin = plugin;
        assert_plugin_scope_invariants(&host);
        assert!(is_packaged_disposition(plugin.disposition));
    }

    #[test]
    fn reference_file_layout_invariant_rejects_merge_traversal_and_absolute_paths() {
        let valid = PluginCell::reference_file("roles/{name}.md");
        let mut merging = valid;
        merging.layout.merge = true;
        let mut escaping = valid;
        escaping.layout.path_template = "../roles/{name}.md";
        let mut absolute = valid;
        absolute.layout.path_template = "/roles/{name}.md";
        for (plugin, expected) in [
            (merging, "must not merge"),
            (escaping, "must not contain `..`"),
            (absolute, "must be relative"),
        ] {
            let mut host = capability::CODEX;
            host.kinds.0[ArtifactKind::Subagent.index()].plugin = plugin;
            let error = std::panic::catch_unwind(|| assert_plugin_scope_invariants(&host))
                .expect_err("the registry must reject an invalid reference-file layout");
            let message = error.downcast_ref::<String>().expect("layout diagnostic");
            assert!(message.contains(expected), "{message}");
        }
    }

    #[test]
    fn plugin_scope_invariants() {
        for host in capability::all() {
            assert_plugin_scope_invariants(host);
        }
    }

    fn assert_plugin_scope_invariants(host: &capability::HostCapabilities) {
        for kind in ArtifactKind::all() {
            let cell = host.kinds.get(*kind);
            let plugin = cell.plugin;

            if plugin.disposition == PluginDisposition::Project {
                assert_eq!(
                    cell.disposition,
                    Disposition::Native,
                    "{} {kind:?}: Project plugin cell requires Native project cell",
                    host.id
                );
            }
            if matches!(
                plugin.disposition,
                PluginDisposition::Native | PluginDisposition::ReferenceFile
            ) {
                assert_package_layout(host.id, *kind, plugin);
            }
            if host.package.is_none() {
                assert!(
                    !is_packaged_disposition(plugin.disposition),
                    "{} {kind:?}: host with package: None cannot have {:?}",
                    host.id,
                    plugin.disposition
                );
            }
            if *kind == ArtifactKind::Plugin {
                assert_eq!(plugin.disposition, PluginDisposition::Drop);
                assert!(!plugin.pending);
            }
            if matches!(kind, ArtifactKind::Settings | ArtifactKind::Ignore) {
                assert!(
                    !is_packaged_disposition(plugin.disposition),
                    "{} {kind:?}: Settings/Ignore cannot be Native/Fold/Inline",
                    host.id
                );
            }
        }
    }
}
