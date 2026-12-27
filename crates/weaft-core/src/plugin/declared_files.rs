use crate::diag::WeftError;
use crate::fs::CompanionFile;
use crate::ir::{DeclaredPackageFile, PluginManifest, ProjectInfo, info_hosts};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;

const CONTROL_PATHS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".weaft",
    "dist",
    "fragments",
    "hooks/hooks.json",
    "native",
    "partials",
    "plugin.yaml",
    "scripts/weaft-adapter.py",
    "weaft.yaml",
    ".claude-plugin",
    ".codex-plugin",
    ".cursor-plugin",
];

const SKILL_REGISTRATION_PATHS: &[&str] = &["agents/openai.yaml"];

/// Paths owned by the compiler and by the receiving host's discovery rules.
pub fn reserved_paths(host: &HostCapabilities) -> impl Iterator<Item = &str> {
    let declared = host.package.into_iter().flat_map(|spec| {
        spec.discovery_paths
            .iter()
            .copied()
            .chain(spec.manifest_path)
            .chain(spec.index_path)
    });
    CONTROL_PATHS
        .iter()
        .copied()
        .chain(declared)
        .chain(ArtifactKind::all().iter().flat_map(|kind| {
            let cell = host.kinds.get(*kind).plugin;
            let template = cell.layout.path_template;
            let base = template.split_once("/{").map_or(template, |(base, _)| base);
            let path = (!base.is_empty()).then_some(base);
            let source = (*kind != ArtifactKind::Hook
                && ArtifactKind::from_folder(kind.as_str()).is_some())
            .then_some(kind.as_str());
            path.into_iter().chain(source)
        }))
}

pub(super) fn load(
    name: &str,
    root: &Path,
    info: &ProjectInfo,
    manifest: &PluginManifest,
) -> Result<Vec<DeclaredPackageFile>, WeftError> {
    let hosts = info_hosts(info);
    let mut paths = BTreeSet::new();
    let declared = manifest
        .package_files
        .iter()
        .map(|decl| {
            let error = |reason| WeftError::PluginConfig {
                plugin: name.to_owned(),
                message: format!("package_files path `{}`: {reason}", decl.path),
            };
            let path = relative_file_path(&decl.path).map_err(&error)?;
            if !paths.insert(&decl.path) {
                return Err(error("declared more than once".into()));
            }
            if decl.targets.is_empty() {
                return Err(error("targets must name at least one host".into()));
            }
            let skill_owner = skill_companion_owner(&decl.path)
                .map(|owner| {
                    let owner = format!("skills/{owner}/SKILL.md");
                    contained_file(root, Path::new(&owner))
                        .map(|file| file.authored)
                        .map_err(|reason| {
                            error(format!("reserved skill path requires `{owner}`: {reason}"))
                        })
                })
                .transpose()?;
            let mut seen = BTreeSet::new();
            for id in &decl.targets {
                let Some(host) = hosts.iter().find(|host| host.id == id) else {
                    return Err(error(format!(
                        "target `{id}` is unknown or outside the plugin's targets"
                    )));
                };
                if !seen.insert(id) {
                    return Err(error(format!("target `{id}` is listed twice")));
                }
                if let Some(reserved) = reserved_paths(host).find(|path| {
                    !(skill_owner.is_some() && *path == "skills")
                        && overlaps(&decl.path.to_ascii_lowercase(), &path.to_ascii_lowercase())
                }) {
                    return Err(error(format!("reserved path `{reserved}` for {id}")));
                }
            }
            let source = contained_file(root, path).map_err(error)?;
            Ok(DeclaredPackageFile {
                path: decl.path.clone(),
                targets: decl.targets.clone(),
                mode: if decl.executable { 0o755 } else { 0o644 },
                source,
                skill_owner,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    validate_types(name, manifest, &declared)?;
    Ok(declared)
}

fn validate_types(
    name: &str,
    manifest: &PluginManifest,
    declared: &[DeclaredPackageFile],
) -> Result<(), WeftError> {
    if let Some(types) = manifest
        .targets
        .as_ref()
        .and_then(|targets| targets.claude_code.as_ref())
        .and_then(|claude| claude.types.as_deref())
    {
        let error = |message| WeftError::PluginConfig {
            plugin: name.to_owned(),
            message: format!("targets.claude-code.types `{types}`: {message}"),
        };
        claude_types_path(types).map_err(error)?;
        if !declared.iter().any(|file| {
            file.path == types
                && file.skill_owner.is_none()
                && file.targets.iter().any(|id| id == "claude-code")
        }) {
            return Err(error("must name a Claude package_files entry".into()));
        }
    }
    Ok(())
}

/// Recognize the owner of a normalized, non-component path beneath a directory skill.
pub fn skill_companion_owner(path: &str) -> Option<&str> {
    let (owner, companion) = path.strip_prefix("skills/")?.split_once('/')?;
    let companion = companion.to_ascii_lowercase();
    (!owner.eq_ignore_ascii_case("SKILL.md")
        && !companion.split('/').any(|part| part == "skill.md")
        && !SKILL_REGISTRATION_PATHS
            .iter()
            .any(|reserved| overlaps(&companion, reserved)))
    .then_some(owner)
}

pub fn overlaps(path: &str, other: &str) -> bool {
    path == other
        || path
            .strip_prefix(other)
            .is_some_and(|rest| rest.starts_with('/'))
        || other
            .strip_prefix(path)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Parse a normalized, named relative path without admitting directories, globs or drive names.
pub fn relative_file_path(path: &str) -> Result<&Path, String> {
    if path.split('/').any(|part| {
        matches!(part, "" | "." | "..")
            || part.ends_with(['.', ' '])
            || part
                .chars()
                .any(|ch| ch.is_control() || "<>:\"\\|?*".contains(ch))
    }) {
        return Err("expected an exact, portable relative file path".into());
    }
    Ok(Path::new(path))
}

/// The path to a Claude plugin's `TypeScript` contract, relative to the package.
pub fn claude_types_path(path: &str) -> Result<&Path, String> {
    if !path.ends_with(".d.ts") {
        return Err("expected a TypeScript declaration file ending in .d.ts".into());
    }
    relative_file_path(path)
}

/// Inspect every path component without following a link.
pub fn contained_file(root: &Path, path: &Path) -> Result<CompanionFile, String> {
    let mut current: PathBuf = root.into();
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        let std::path::Component::Normal(name) = part else {
            return Err("expected a relative file path".into());
        };
        current.push(name);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| format!("cannot inspect `{}`: {error}", current.display()))?;
        if is_link(&metadata) {
            return Err(format!("has a link at `{}`", current.display()));
        }
        if if parts.peek().is_some() {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        } {
            return Err(format!(
                "`{}` must be a regular file or parent directory",
                current.display()
            ));
        }
    }
    Ok(CompanionFile {
        authored: current.clone(),
        target: current,
    })
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x0400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}
