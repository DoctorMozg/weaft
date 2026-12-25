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
#[path = "discover_tests.rs"]
mod tests;
