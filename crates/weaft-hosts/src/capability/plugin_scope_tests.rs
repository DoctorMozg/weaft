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

#[test]
fn plugin_scope_cells_match_expected_layouts() {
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
            ("claude-code", K::Command) => PluginCell::native("commands/{name}.md", true),
            ("claude-code", K::McpServer) => PluginCell::native(".mcp.json", true),
            ("codex", K::McpServer) => PluginCell {
                disposition: PluginDisposition::NativeOptIn,
                ..PluginCell::native(".codex-plugin/mcp.json", false)
            },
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
            | PluginDisposition::NativeOptIn
            | PluginDisposition::Fold { .. }
            | PluginDisposition::ReferenceFile
            | PluginDisposition::Inline
    )
}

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
            PluginDisposition::Native
                | PluginDisposition::NativeOptIn
                | PluginDisposition::ReferenceFile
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

#[test]
fn only_codex_folds_subagents_into_reference_files() {
    let with_reference_roles: Vec<_> = capability::all()
        .iter()
        .filter(|host| host.has_reference_roles())
        .map(|host| host.id)
        .collect();
    assert_eq!(with_reference_roles, ["codex"]);
}
