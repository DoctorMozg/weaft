//! Collection discovery: validate `plugins_dir`, find the plugins under it and check their names.

use super::merge::effective_info;
use super::{Collection, Marketplace, Plugin, PluginManifest};
use crate::diag::{Diagnostic, WeftError};
use crate::hooks::HookAdvisory;
use crate::ir::ProjectInfo;
use crate::parse::{
    ArtifactObserver, LoadedArtifacts, load_artifacts_with_shadowed, parse_yaml, plugin_singletons,
    read, subdirectories, yaml_label, yaml_span,
};
use std::path::{Component, Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLP009;
use yaml_serde::Value;

const KEBAB_REASON: &str =
    "must be kebab-case: lowercase letters and digits joined by single hyphens";
const PREFIX_REASON: &str = "must not start with `claude-` or `anthropic-`";
const RELATIVE_REASON: &str = "must be a relative path inside the project";
const RESERVED_REASON: &str = "must not be fragments, assets or a kind folder";
const MISSING_REASON: &str = "does not exist or is not a directory";

/// Source folders that must live inside a plugin once `plugins_dir:` is set.
pub(crate) const ROOT_SOURCES: [&str; 6] = [
    "skills",
    "agents",
    "instructions",
    "commands",
    "hooks",
    "assets",
];

/// Whether `name` is kebab-case: `^[a-z0-9]+(-[a-z0-9]+)*$`.
pub fn is_kebab_name(name: &str) -> bool {
    name.split('-').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    })
}

/// Check a plugin directory name against ADR-0013 item 5.
pub fn validate_plugin_name(name: &str) -> Result<(), WeftError> {
    let reason = if !is_kebab_name(name) {
        KEBAB_REASON
    } else if name.starts_with("claude-") || name.starts_with("anthropic-") {
        PREFIX_REASON
    } else {
        return Ok(());
    };
    Err(WeftError::PluginName {
        name: name.to_owned(),
        reason,
    })
}

/// The directories directly under `plugins_dir`, sorted, each flagged when it is a symlink to a
/// directory. Symlinks are reported and skipped rather than followed, so a plugin's sources
/// always live inside `plugins_dir`.
fn candidate_dirs(plugins_dir: &Path) -> Result<Vec<(PathBuf, bool)>, WeftError> {
    let mut dirs: Vec<(PathBuf, bool)> = subdirectories(plugins_dir)?
        .into_iter()
        .map(|dir| (dir, false))
        .collect();
    let entries = std::fs::read_dir(plugins_dir).map_err(|source| WeftError::Read {
        path: plugins_dir.to_path_buf(),
        source,
    })?;
    dirs.extend(
        entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_symlink()))
            .map(|e| e.path())
            .filter(|path| path.is_dir())
            .map(|path| (path, true)),
    );
    dirs.sort();
    Ok(dirs)
}

/// The `skipped_dir` warning for a directory under `plugins_dir` that is not loaded as a plugin:
/// a symlink, or a directory with no kind folder and no `plugin.yaml`.
fn skipped_dir(root: &Path, dir: &Path, symlink: bool) -> Option<Diagnostic> {
    let reason = if symlink {
        "is a symlink; symlinked plugin directories are not followed"
    } else if is_plugin_dir(dir) {
        return None;
    } else {
        "is not a plugin (no kind folder or plugin.yaml)"
    };
    Some(Diagnostic::warning(
        &WLP009,
        format!("`{}` {reason}; skipped", relative_display(root, dir)),
    ))
}

/// Discover the plugins of a collection rooted at `root`. Returns the collection and the
/// parse-time warnings (`skipped_dir`).
pub(crate) fn load_collection(
    root: &Path,
    info: &ProjectInfo,
    observe: &mut ArtifactObserver<'_>,
) -> Result<(Collection, Vec<Diagnostic>), WeftError> {
    let raw = info.plugins_dir.as_ref().unwrap_or(&Value::Null);
    let plugins_dir = resolve_plugins_dir(root, raw)?;
    check_project_root(root)?;
    let marketplace = load_marketplace(info)?;

    let canonical_root = std::fs::canonicalize(root).map_err(|source| WeftError::Read {
        path: root.to_path_buf(),
        source,
    })?;
    let mut warnings = Vec::new();
    let mut plugins = Vec::new();
    for (dir, symlink) in candidate_dirs(&plugins_dir)? {
        if let Some(warning) = skipped_dir(root, &dir, symlink) {
            warnings.push(warning);
            continue;
        }
        let name = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        validate_plugin_name(&name)?;
        let root_files = super::files::discover(root, &name, &dir, &mut warnings)?;
        let (mut plugin, hook_advisories) = load_plugin(
            (name, dir),
            info,
            (canonical_root.as_path(), marketplace.as_ref()),
            observe,
        )?;
        warnings.extend(
            hook_advisories
                .iter()
                .map(|a| a.to_diagnostic().with_plugin(Some(&plugin.name))),
        );
        plugin.root_files = root_files;
        plugins.push(plugin);
    }
    if plugins.is_empty() {
        return Err(WeftError::PluginsDir {
            value: value_text(raw),
            reason: "contains no plugin",
        });
    }
    let names = plugins
        .iter()
        .map(|plugin| plugin.name.as_str())
        .collect::<Vec<_>>();
    let shared_resources =
        crate::shared_resources::load(root, &plugins_dir, &info.shared_resources, &names)?;
    Ok((
        Collection {
            plugins_dir,
            marketplace,
            plugins,
            shared_resources,
        },
        warnings,
    ))
}

fn load_marketplace(info: &ProjectInfo) -> Result<Option<Marketplace>, WeftError> {
    info.marketplace
        .as_ref()
        .map(|value| {
            yaml_serde::from_value(value.clone()).map_err(|error| WeftError::Marketplace {
                message: error.to_string(),
            })
        })
        .transpose()
}

fn check_project_root(root: &Path) -> Result<(), WeftError> {
    if let Some(folder) = ROOT_SOURCES
        .into_iter()
        .find(|folder| root.join(folder).is_dir())
    {
        return Err(WeftError::RootSources {
            folder: folder.to_owned(),
        });
    }
    Ok(())
}

/// Validate the raw `plugins_dir:` value; it must name a strict descendant of `root`.
fn resolve_plugins_dir(root: &Path, raw: &Value) -> Result<PathBuf, WeftError> {
    let error = |reason| WeftError::PluginsDir {
        value: value_text(raw),
        reason,
    };
    let Value::String(text) = raw else {
        return Err(error(RELATIVE_REASON));
    };
    let segments: Vec<&str> = text.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let rooted = text.starts_with(['/', '\\'])
        || Path::new(text)
            .components()
            .any(|c| matches!(c, Component::Prefix(_) | Component::RootDir));
    if segments.is_empty() || rooted || segments.iter().any(|s| *s == "." || *s == "..") {
        return Err(error(RELATIVE_REASON));
    }
    let first = segments[0];
    if first == "fragments" || first == "assets" || ArtifactKind::from_folder(first).is_some() {
        return Err(error(RESERVED_REASON));
    }
    let path = root.join(text);
    if !path.is_dir() {
        return Err(error(MISSING_REASON));
    }
    let base = if root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        root
    };
    let canonical = |p: &Path| {
        p.canonicalize().map_err(|source| WeftError::Read {
            path: p.to_path_buf(),
            source,
        })
    };
    let (canonical_root, canonical_dir) = (canonical(base)?, canonical(&path)?);
    if canonical_dir == canonical_root {
        return Err(error("resolves to the project root"));
    }
    if !canonical_dir.starts_with(&canonical_root) {
        return Err(error("resolves outside the project"));
    }
    Ok(path)
}

/// A plugin directory holds a kind folder or a `plugin.yaml`.
pub(crate) fn is_plugin_dir(dir: &Path) -> bool {
    dir.join("plugin.yaml").is_file()
        || ArtifactKind::all().iter().any(|kind| {
            ArtifactKind::from_folder(kind.as_str()) == Some(*kind)
                && dir.join(kind.as_str()).is_dir()
        })
}

/// Load one plugin: its `plugin.yaml`, its effective info, its file-backed artifacts and its
/// `McpServer` singleton, plus the advisories raised while reading its `hooks/`.
fn load_plugin(
    (name, dir): (String, PathBuf),
    project: &ProjectInfo,
    (canonical_root, marketplace): (&Path, Option<&Marketplace>),
    observe: &mut ArtifactObserver<'_>,
) -> Result<(Plugin, Vec<HookAdvisory>), WeftError> {
    check_plugin_symlinks(&name, &dir, canonical_root)?;
    let manifest = read_manifest(&name, &dir, marketplace.map(|market| market.name.as_str()))?;
    let info = effective_info(project, &name, &manifest)?;
    let LoadedArtifacts {
        mut artifacts,
        shadowed,
        hook_advisories,
    } = load_artifacts_with_shadowed(&dir, Some((&name, canonical_root)), observe)?;
    // Plan decision 17: a manifest-only kind (reachable through a `kind:` override) belongs in
    // weaft.yaml, never in a plugin's Markdown.
    if let Some(artifact) = artifacts
        .iter()
        .find(|a| ArtifactKind::from_folder(a.kind.as_str()) != Some(a.kind))
    {
        return Err(WeftError::PluginConfig {
            plugin: name,
            message: format!(
                "`{}` declares `kind: {}`, which only weaft.yaml can declare",
                relative_display(&dir, &artifact.source_path),
                artifact.kind.serde_name()
            ),
        });
    }
    artifacts.extend(plugin_singletons(&info));
    let shadowed_skills = shadowed
        .iter()
        .map(|path| path.strip_prefix(&dir).unwrap_or(path).to_path_buf())
        .collect();
    Ok((
        Plugin {
            name,
            dir,
            manifest,
            info,
            artifacts,
            shadowed_skills,
            root_files: Default::default(),
        },
        hook_advisories,
    ))
}

/// Parse `plugin.yaml`; an absent or empty file means all defaults.
fn read_manifest(
    plugin: &str,
    dir: &Path,
    home_marketplace: Option<&str>,
) -> Result<PluginManifest, WeftError> {
    let path = dir.join("plugin.yaml");
    if !path.is_file() {
        return Ok(PluginManifest::default());
    }
    let src = read(&path)?;
    let text = src.strip_prefix('\u{feff}').unwrap_or(&src);
    if matches!(parse_yaml::<Value>(text), Ok(Value::Null)) {
        return Ok(PluginManifest::default());
    }
    let manifest: PluginManifest = parse_yaml(text).map_err(|e| WeftError::PluginManifest {
        plugin: plugin.to_owned(),
        label: yaml_label(&e),
        span: yaml_span(&e, text),
        src: text.to_owned(),
    })?;
    let mut identities = std::collections::BTreeSet::new();
    for reference in &manifest.dependencies {
        let (name, marketplace) = reference
            .split_once('@')
            .map_or((reference.as_str(), None), |(name, marketplace)| {
                (name, Some(marketplace))
            });
        if !is_kebab_name(name) || marketplace.is_some_and(|market| !is_kebab_name(market)) {
            return Err(WeftError::PluginConfig {
                plugin: plugin.to_owned(),
                message: format!(
                    "invalid dependency `{reference}`: expected a kebab-case name or name@marketplace"
                ),
            });
        }
        if !identities.insert((name, marketplace.or(home_marketplace))) {
            return Err(WeftError::PluginConfig {
                plugin: plugin.to_owned(),
                message: format!("duplicate dependency `{reference}`"),
            });
        }
    }
    Ok(manifest)
}

/// Refuse a path inside a plugin that cannot be resolved inside `canonical_root`.
pub(crate) fn check_contained_path(
    plugin: &str,
    plugin_dir: &Path,
    candidate: &Path,
    canonical_root: &Path,
) -> Result<PathBuf, WeftError> {
    let target = std::fs::canonicalize(candidate).map_err(|source| WeftError::PluginConfig {
        plugin: plugin.to_owned(),
        message: format!(
            "cannot resolve `{}`: {source}",
            relative_display(plugin_dir, candidate)
        ),
    })?;
    if !target.starts_with(canonical_root) {
        return Err(WeftError::PluginConfig {
            plugin: plugin.to_owned(),
            message: format!(
                "resolves outside the project:\n`{}`",
                relative_display(plugin_dir, candidate)
            ),
        });
    }
    Ok(target)
}

/// Check the manifest and directories that discovery can open through a symlink.
fn check_plugin_symlinks(plugin: &str, dir: &Path, canonical_root: &Path) -> Result<(), WeftError> {
    let mut entries = vec!["plugin.yaml", "assets"];
    for kind in ArtifactKind::all() {
        if ArtifactKind::from_folder(kind.as_str()) == Some(*kind) {
            entries.push(kind.as_str());
        }
    }
    for rel in entries {
        let candidate = dir.join(rel);
        if std::fs::symlink_metadata(&candidate).is_ok_and(|meta| meta.file_type().is_symlink()) {
            check_contained_path(plugin, dir, &candidate, canonical_root)?;
        }
    }
    Ok(())
}

/// `path` relative to `root`, with `/` separators.
fn relative_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The raw value as written, for error messages.
fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => yaml_serde::to_string(other)
            .map(|s| s.trim_end().to_owned())
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::WeftError;
    use crate::plugin::test_support::Tree;
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules::WLP009;

    const RELATIVE: &str = "must be a relative path inside the project";
    const RESERVED: &str = "must not be fragments, assets or a kind folder";
    const MISSING: &str = "does not exist or is not a directory";
    const KEBAB: &str = "must be kebab-case: lowercase letters and digits joined by single hyphens";
    const PREFIX: &str = "must not start with `claude-` or `anthropic-`";

    fn plugins_dir_reason(err: WeftError) -> &'static str {
        match err {
            WeftError::PluginsDir { reason, .. } => reason,
            other => panic!("expected a plugins_dir error, got {other:?}"),
        }
    }

    #[test]
    fn discover_two_plugins() {
        let tree = Tree::collection("two", "");
        tree.prose("plugins/beta/agents/b.md")
            .prose("plugins/alpha/skills/a.md");
        let project = tree.load().unwrap();
        let collection = project.collection.as_ref().expect("a collection");
        assert_eq!(collection.plugins_dir, tree.root().join("plugins"));
        let names: Vec<_> = collection.plugins.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["alpha", "beta"]);

        let alpha = &collection.plugins[0];
        assert_eq!(alpha.dir, tree.root().join("plugins/alpha"));
        assert_eq!(alpha.artifacts.len(), 1);
        assert_eq!(alpha.artifacts[0].kind, ArtifactKind::Skill);
        assert_eq!(alpha.artifacts[0].frontmatter.name, "a");
        assert!(alpha.info.settings.is_none() && alpha.info.ignore.is_empty());
        assert!(alpha.info.plugin.is_none());

        let beta = &collection.plugins[1];
        assert_eq!(beta.artifacts.len(), 1);
        assert_eq!(beta.artifacts[0].kind, ArtifactKind::Subagent);
        assert_eq!(beta.artifacts[0].frontmatter.name, "b");

        assert!(
            project
                .artifacts
                .iter()
                .all(|a| ArtifactKind::from_folder(a.kind.as_str()).is_none())
        );
        assert!(project.warnings.is_empty());
    }

    #[test]
    fn plugins_dir_rejects_invalid_values() {
        let cases: &[(&str, &str)] = &[
            ("plugins_dir:", RELATIVE),
            ("plugins_dir: 3", RELATIVE),
            ("plugins_dir: ''", RELATIVE),
            ("plugins_dir: .", RELATIVE),
            ("plugins_dir: ../x", RELATIVE),
            ("plugins_dir: /abs", RELATIVE),
            ("plugins_dir: a/../plugins", RELATIVE),
            ("plugins_dir: plugins/./x", RELATIVE),
            ("plugins_dir: skills", RESERVED),
            ("plugins_dir: fragments", RESERVED),
            ("plugins_dir: assets/plugins", RESERVED),
            ("plugins_dir: missing", MISSING),
        ];
        for (i, (line, reason)) in cases.iter().enumerate() {
            let tree = Tree::new(&format!("bad-{i}"), &format!("{line}\n"));
            tree.prose("plugins/alpha/skills/a.md");
            let err = tree.load().expect_err(line);
            assert!(
                err.to_string().starts_with("invalid plugins_dir `"),
                "{err}"
            );
            assert_eq!(plugins_dir_reason(err), *reason, "{line}");
        }
    }

    #[test]
    fn plugins_dir_must_be_a_directory() {
        let tree = Tree::new("file", "plugins_dir: plugins\n");
        tree.file("plugins", "not a dir\n");
        assert_eq!(plugins_dir_reason(tree.load().unwrap_err()), MISSING);
    }

    #[cfg(unix)]
    #[test]
    fn plugins_dir_symlinks_stay_inside_the_project() {
        let outside = Tree::new("outside-target", "");
        outside.prose("alpha/skills/a.md");
        let tree = Tree::new("outside", "plugins_dir: link\n");
        std::os::unix::fs::symlink(outside.root(), tree.root().join("link")).unwrap();
        assert_eq!(
            plugins_dir_reason(tree.load().unwrap_err()),
            "resolves outside the project"
        );

        let tree = Tree::new("self", "plugins_dir: link\n");
        tree.prose("alpha/skills/a.md");
        std::os::unix::fs::symlink(".", tree.root().join("link")).unwrap();
        assert_eq!(
            plugins_dir_reason(tree.load().unwrap_err()),
            "resolves to the project root"
        );
    }

    #[test]
    fn plugins_dir_empty_is_error() {
        let tree = Tree::collection("empty", "");
        tree.dir("plugins");
        assert_eq!(
            plugins_dir_reason(tree.load().unwrap_err()),
            "contains no plugin"
        );

        let tree = Tree::collection("notes", "");
        tree.file("plugins/notes/readme.md", "notes\n");
        assert_eq!(
            plugins_dir_reason(tree.load().unwrap_err()),
            "contains no plugin"
        );
    }

    #[test]
    fn plugin_names_must_be_kebab() {
        for bad in ["My_Plugin", "a--b", "-x", "x-", "my.tools", "my_tools", ""] {
            assert!(!is_kebab_name(bad), "{bad}");
            let err = validate_plugin_name(bad).unwrap_err();
            assert!(
                matches!(&err, WeftError::PluginName { name, reason } if name == bad && *reason == KEBAB),
                "{bad}: {err:?}"
            );
        }
        for bad in ["claude-tools", "anthropic-x"] {
            assert!(is_kebab_name(bad));
            let err = validate_plugin_name(bad).unwrap_err();
            assert!(
                matches!(&err, WeftError::PluginName { reason, .. } if *reason == PREFIX),
                "{bad}: {err:?}"
            );
        }
        for good in ["claudex", "a1-b2", "0", "claude"] {
            assert!(validate_plugin_name(good).is_ok(), "{good}");
        }

        let tree = Tree::collection("badname", "");
        tree.prose("plugins/My_Plugin/skills/a.md");
        let err = tree.load().unwrap_err();
        assert!(
            err.to_string().contains("invalid plugin name `My_Plugin`"),
            "{err}"
        );
    }

    #[test]
    fn folded_names_never_both_load() {
        let tree = Tree::collection("folded", "");
        tree.prose("plugins/my-tools/skills/a.md")
            .prose("plugins/my_tools/skills/b.md");
        let err = tree.load().unwrap_err();
        assert!(
            matches!(&err, WeftError::PluginName { name, .. } if name == "my_tools"),
            "{err:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_plugin_dir_is_skipped_with_warning() {
        let tree = Tree::collection("symlinked-plugin", "");
        tree.prose("plugins/alpha/skills/a.md")
            .prose("elsewhere/beta/skills/b.md");
        std::os::unix::fs::symlink(
            tree.root().join("elsewhere/beta"),
            tree.root().join("plugins/beta"),
        )
        .unwrap();
        let project = tree.load().unwrap();
        let names: Vec<_> = project
            .collection
            .as_ref()
            .unwrap()
            .plugins
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, ["alpha"]);
        assert_eq!(project.warnings.len(), 1, "got: {:?}", project.warnings);
        let warning = &project.warnings[0];
        assert_eq!(warning.rule(), &WLP009);
        assert_eq!(
            warning.message,
            "`plugins/beta` is a symlink; symlinked plugin directories are not followed; skipped"
        );
    }

    #[test]
    fn assets_only_dir_is_skipped_with_warning() {
        let tree = Tree::collection("assets-only", "");
        tree.file("plugins/x/assets/n.txt", "n\n")
            .prose("plugins/alpha/skills/a.md")
            .file("plugins/stray.md", "ignored\n");
        let project = tree.load().unwrap();
        let names: Vec<_> = project
            .collection
            .as_ref()
            .unwrap()
            .plugins
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, ["alpha"]);
        assert_eq!(project.warnings.len(), 1);
        let warning = &project.warnings[0];
        assert_eq!(warning.rule(), &WLP009);
        assert!(!warning.is_error());
        assert_eq!(
            warning.message,
            "`plugins/x` is not a plugin (no kind folder or plugin.yaml); skipped"
        );
        assert!(warning.plugin.is_none());

        let tree = Tree::collection("assets-alone", "");
        tree.file("plugins/x/assets/n.txt", "n\n");
        assert_eq!(
            plugins_dir_reason(tree.load().unwrap_err()),
            "contains no plugin"
        );
    }

    #[test]
    fn plugin_yaml_only_plugin_has_no_artifacts() {
        let tree = Tree::collection("yaml-only", "");
        tree.file(
            "plugins/empty/plugin.yaml",
            "\u{feff}description: Nothing yet.\n",
        );
        let project = tree.load().unwrap();
        let plugins = &project.collection.as_ref().unwrap().plugins;
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].name, "empty");
        assert!(plugins[0].artifacts.is_empty());
        assert_eq!(
            plugins[0].manifest.description.as_deref(),
            Some("Nothing yet.")
        );

        let tree = Tree::collection("yaml-blank", "");
        tree.file("plugins/blank/plugin.yaml", "");
        let project = tree.load().unwrap();
        assert!(
            project.collection.unwrap().plugins[0]
                .manifest
                .description
                .is_none()
        );
    }

    #[test]
    fn root_sources_rejected() {
        for folder in [
            "skills",
            "assets",
            "agents",
            "instructions",
            "commands",
            "hooks",
        ] {
            let tree = Tree::collection(&format!("root-{folder}"), "");
            tree.prose("plugins/alpha/skills/a.md").dir(folder);
            let err = tree.load().unwrap_err();
            assert!(
                matches!(&err, WeftError::RootSources { folder: f } if f == folder),
                "{folder}: {err:?}"
            );
            assert!(
                err.to_string()
                    .contains(&format!("`{folder}/` at the project root"))
            );
        }
        let tree = Tree::collection("root-fragments", "");
        tree.prose("plugins/alpha/skills/a.md").dir("fragments");
        assert!(tree.load().is_ok());
    }

    #[test]
    fn plugin_yaml_unknown_key_has_span() {
        let tree = Tree::collection("unknown-key", "");
        tree.file(
            "plugins/alpha/plugin.yaml",
            "description: d\nsettings: {}\n",
        );
        let err = tree.load().unwrap_err();
        assert_eq!(err.to_string(), "invalid plugin.yaml for plugin `alpha`");
        match err {
            WeftError::PluginManifest { plugin, label, .. } => {
                assert_eq!(plugin, "alpha");
                assert!(label.contains("settings"), "{label}");
            },
            other => panic!("expected a manifest error, got {other:?}"),
        }
    }

    #[test]
    fn collection_marketplace_is_typed() {
        let tree = Tree::collection("market", "marketplace: {name: m, owner: {name: o}}\n");
        tree.prose("plugins/alpha/skills/a.md");
        let project = tree.load().unwrap();
        let market = project
            .collection
            .unwrap()
            .marketplace
            .expect("typed marketplace");
        assert_eq!(
            (market.name.as_str(), market.owner.name.as_str()),
            ("m", "o")
        );

        let tree = Tree::collection("market-absent", "");
        tree.prose("plugins/alpha/skills/a.md");
        assert!(
            tree.load()
                .unwrap()
                .collection
                .unwrap()
                .marketplace
                .is_none()
        );

        let tree = Tree::collection("market-bad", "marketplace: 7\n");
        tree.prose("plugins/alpha/skills/a.md");
        let err = tree.load().unwrap_err();
        assert!(matches!(err, WeftError::Marketplace { .. }), "{err:?}");
        let code = miette::Diagnostic::code(&err).unwrap().to_string();
        assert_eq!(code, "weaft::plugin::marketplace");
    }

    #[test]
    fn collection_never_synthesizes_plugin_singleton() {
        let tree = Tree::collection("identity", "plugin:\n  name: x\n");
        tree.prose("plugins/alpha/skills/a.md");
        let project = tree.load().unwrap();
        let plugins = &project.collection.as_ref().unwrap().plugins;
        assert!(
            project
                .artifacts
                .iter()
                .chain(plugins.iter().flat_map(|p| &p.artifacts))
                .all(|a| a.kind != ArtifactKind::Plugin)
        );
    }

    #[test]
    fn plugin_markdown_cannot_declare_manifest_kinds() {
        let settings = "---\nname: s\ndescription: S.\nkind: settings\n---\nBody.\n";
        let tree = Tree::collection("manifest-kind", "");
        tree.file("plugins/alpha/instructions/s.md", settings);
        let err = tree.load().unwrap_err();
        assert_eq!(
            err.to_string(),
            "plugin `alpha`: `instructions/s.md` declares `kind: settings`, which only weaft.yaml can declare"
        );
        let code = miette::Diagnostic::code(&err).unwrap().to_string();
        assert_eq!(code, "weaft::plugin::config");

        let flat = Tree::new("manifest-kind-flat", "");
        flat.file("instructions/s.md", settings);
        let project = flat.load().unwrap();
        assert!(
            project
                .artifacts
                .iter()
                .any(|a| a.kind == ArtifactKind::Settings && a.frontmatter.name == "s")
        );
    }

    #[test]
    fn shadowed_flat_skill_retained_in_collections() {
        let tree = Tree::collection("shadowed", "");
        tree.prose("plugins/alpha/skills/x.md")
            .prose("plugins/alpha/skills/x/SKILL.md")
            .prose("plugins/alpha/skills/y.md");
        let project = tree.load().unwrap();
        let alpha = &project.collection.as_ref().unwrap().plugins[0];
        let skills: Vec<_> = alpha
            .artifacts
            .iter()
            .filter(|a| a.kind == ArtifactKind::Skill)
            .map(|a| {
                a.source_path
                    .strip_prefix(&alpha.dir)
                    .unwrap()
                    .to_path_buf()
            })
            .collect();
        assert_eq!(
            skills,
            [PathBuf::from("skills/x/SKILL.md"), "skills/y.md".into()]
        );
        assert_eq!(alpha.shadowed_skills, [PathBuf::from("skills/x.md")]);

        let flat = Tree::new("shadowed-flat", "");
        flat.prose("skills/x.md").prose("skills/x/SKILL.md");
        let project = flat.load().unwrap();
        let skills: Vec<_> = project
            .artifacts
            .iter()
            .map(|a| {
                a.source_path
                    .strip_prefix(flat.root())
                    .unwrap()
                    .to_path_buf()
            })
            .collect();
        assert_eq!(skills, [PathBuf::from("skills/x/SKILL.md")]);
    }

    #[cfg(unix)]
    #[test]
    fn plugin_internal_symlink_escaping_root_is_rejected() {
        use std::os::unix::fs::symlink;
        let outside =
            std::env::temp_dir().join(format!("weaft-discover-ext-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&outside));
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("leak.txt"), "secret").unwrap();

        let tree = Tree::collection("inner-symlink", "");
        tree.prose("plugins/alpha/skills/a.md");
        symlink(&outside, tree.root().join("plugins/alpha/assets")).unwrap();
        let err = tree.load().unwrap_err();
        assert!(
            matches!(err, WeftError::PluginConfig { ref plugin, ref message }
                if plugin == "alpha" && message.contains("resolves outside the project")),
            "expected PluginConfig error; got: {err:?}"
        );
        drop(std::fs::remove_dir_all(&outside));
    }
}
