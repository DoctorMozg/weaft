//! Discover plugin-root support files before host placement or template rendering.

use crate::diag::{Diagnostic, WeftError};
use crate::fs::{CompanionFile, has_hidden_component, relative_display, walk_companions};
use crate::ir::{DeclaredPackageFile, Icon, PluginManifest, ProjectInfo, RootFiles, info_hosts};
use crate::variants::markdown;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLP021;
use weaft_hosts::variants::variant_path;

const FOLDERS: [&str; 4] = ["scripts", "shared", "references", "workflows"];
const ICON_EXTENSIONS: [&str; 5] = ["png", "svg", "jpg", "jpeg", "webp"];

impl RootFiles {
    fn add_readme(&mut self, file: CompanionFile, name: &str) -> Result<(), String> {
        if name == "README.md" {
            self.readme = Some(file);
        } else if variant_path(Path::new(name))
            .is_ok_and(|variant| variant.is_some_and(|(logical, _)| !renders_markdown(&logical)))
        {
            self.files.reject(
                Path::new(name),
                "README variants must use README.md##<host-id>.j2".into(),
            );
        } else {
            // Sorted entries put the literal README before its template.
            if self.readme.is_some() {
                return Err("choose either README.md or README.md.j2".into());
            }
            self.files
                .insert(Path::new(name), file.clone(), true, |_| None);
            self.members.push(file);
        }
        Ok(())
    }
}

/// Only the opt-in README template changes its package name.
pub fn destination(path: &Path) -> &Path {
    if path == Path::new("README.md.j2") {
        Path::new("README.md")
    } else {
        path
    }
}

pub fn renders_markdown(path: &Path) -> bool {
    path == Path::new("README.md.j2")
        || (path.starts_with("shared") || path.starts_with("references")) && markdown(path)
}

pub(super) fn discover(
    project: &Path,
    (plugin, root): (&str, &Path),
    declared: Vec<DeclaredPackageFile>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<RootFiles, WeftError> {
    let error = |message| WeftError::PluginConfig {
        plugin: plugin.to_owned(),
        message,
    };
    let canonical = root
        .canonicalize()
        .map_err(|e| error(format!("cannot resolve {}: {e}", root.display())))?;
    let mut entries = root
        .read_dir()
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|e| error(format!("cannot read {}: {e}", root.display())))?;
    entries.sort_by_key(std::fs::DirEntry::file_name);

    let mut files = RootFiles {
        declared,
        ..RootFiles::default()
    };
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let path = entry.path();
        if name.starts_with('.') || files.declares_source(&path) {
            continue;
        }
        if FOLDERS.contains(&name.as_ref()) {
            let target = contained(&canonical, &path).map_err(&error)?;
            if target.is_dir() {
                discover_folder(&canonical, root, &path, target, &mut files).map_err(&error)?;
                continue;
            }
        }
        if discover_readme_or_icon(&canonical, &path, &name, &mut files).map_err(&error)? {
            continue;
        }
        if matches!(
            name.as_ref(),
            "plugin.yaml" | "assets" | "native" | "partials"
        ) || ArtifactKind::from_folder(&name).is_some()
            || files
                .declared
                .iter()
                .any(|file| file.source.authored.starts_with(&path))
        {
            continue;
        }
        warnings.push(Diagnostic::warning(
            &WLP021,
            format!(
                "plugin `{plugin}`: `{}` is excluded from compiled host packages; recognized entries are kind folders, plugin.yaml, assets/, scripts/, shared/, references/, workflows/, README.md or README.md.j2 and icon.<ext>",
                relative_display(project, &path)
            ),
        ));
    }
    Ok(files)
}

pub(super) fn report_native_inputs(
    (plugin, root): (&str, &Path),
    info: &ProjectInfo,
    manifest: &PluginManifest,
    warnings: &mut Vec<Diagnostic>,
) {
    let hosts = info_hosts(info);
    for id in manifest.native_hooks.keys() {
        if !hosts.iter().any(|host| host.id == id) {
            warnings.push(
                Diagnostic::warning(
                    &WLP021,
                    format!("native_hooks target `{id}` is outside the plugin's targets"),
                )
                .with_plugin(Some(plugin)),
            );
        }
    }
    let native = root.join("native");
    if native.symlink_metadata().is_err() {
        return;
    }
    for entry in walkdir::WalkDir::new(native)
        .follow_root_links(false)
        .sort_by_file_name()
    {
        let Ok(entry) = entry else {
            if let Err(error) = entry {
                warnings.push(
                    Diagnostic::warning(&WLP021, format!("cannot list native input: {error}"))
                        .with_plugin(Some(plugin)),
                );
            }
            continue;
        };
        let path = entry.path().strip_prefix(root).expect("plugin source");
        if !entry.file_type().is_dir()
            && !manifest
                .native_hooks
                .values()
                .flatten()
                .any(|decl| Path::new(&decl.from) == path)
        {
            warnings.push(
                Diagnostic::warning(
                    &WLP021,
                    format!(
                        "undeclared native input `{}` is excluded from compiled packages",
                        path.display()
                    ),
                )
                .with_plugin(Some(plugin)),
            );
        }
    }
}

fn discover_readme_or_icon(
    root: &Path,
    path: &Path,
    name: &str,
    files: &mut RootFiles,
) -> Result<bool, String> {
    let ext = icon_extension(name);
    if !is_readme(name) && ext.is_none() {
        return Ok(false);
    }
    let Some(target) = contained_visible(root, path)? else {
        return Ok(true);
    };
    let file = CompanionFile {
        authored: path.to_owned(),
        target,
    };
    if let Some(ext) = ext {
        files.icon = Some(validate_icon(name, ext, file, files.icon.as_ref())?);
    } else if file.target.is_file() {
        files.add_readme(file, name)?;
    } else {
        return Ok(false);
    }
    Ok(true)
}

fn discover_workflows(
    root: &Path,
    folder: &Path,
    target: &Path,
) -> Result<Vec<CompanionFile>, String> {
    if has_hidden_component(target.strip_prefix(root).expect("contained directory")) {
        return Ok(Vec::new());
    }
    let read_error = |error| format!("cannot read {}: {error}", folder.display());
    let mut workflows = Vec::new();
    for entry in target.read_dir().map_err(read_error)? {
        let entry = entry.map_err(read_error)?;
        let name = entry.file_name();
        let name = Path::new(&name);
        if name.extension().is_none_or(|ext| ext != "js") || has_hidden_component(name) {
            continue;
        }
        let authored = folder.join(name);
        if let Some(target) = contained_visible(root, &entry.path())?.filter(|path| path.is_file())
        {
            workflows.push(CompanionFile { authored, target });
        }
    }
    workflows.sort_by(|a, b| a.authored.cmp(&b.authored));
    Ok(workflows)
}

fn is_readme(name: &str) -> bool {
    matches!(name, "README.md" | "README.md.j2")
        || Path::new(name).extension().is_some_and(|ext| ext == "j2")
            && (name.starts_with("README.md##") || name.starts_with("README##"))
}

fn icon_extension(name: &str) -> Option<&str> {
    let (stem, ext) = name.split_once('.')?;
    stem.eq_ignore_ascii_case("icon").then_some(ext)
}

fn validate_icon(
    name: &str,
    ext: &str,
    source: CompanionFile,
    previous: Option<&Icon>,
) -> Result<Icon, String> {
    let extension = ext.to_ascii_lowercase();
    if !source.target.is_file() || !ICON_EXTENSIONS.contains(&extension.as_str()) {
        return Err(format!(
            "`{name}` must be a regular icon file with one of: {}",
            ICON_EXTENSIONS.join(", ")
        ));
    }
    if let Some(previous) = previous {
        return Err(format!(
            "multiple icon files: `{}` and `{name}`",
            previous
                .source
                .authored
                .file_name()
                .expect("icon name")
                .to_string_lossy()
        ));
    }
    Ok(Icon { source, extension })
}

fn discover_folder(
    canonical_root: &Path,
    plugin_root: &Path,
    folder: &Path,
    target: PathBuf,
    files: &mut RootFiles,
) -> Result<(), String> {
    if folder.file_name().is_some_and(|name| name == "workflows") {
        files.workflows = discover_workflows(canonical_root, folder, &target)?
            .into_iter()
            .filter(|file| !files.declares_source(&file.authored))
            .collect();
        return Ok(());
    }
    let walked =
        walk_companions(canonical_root, folder, target, false).map_err(|error| match error {
            WeftError::Read { path, source } => format!("cannot read {}: {source}", path.display()),
            error => error.to_string(),
        })?;
    for path in walked.marker_dirs {
        files.files.check_directory(
            path.strip_prefix(plugin_root)
                .expect("plugin-root directory"),
        );
    }
    for file in walked.files {
        if files.declares_source(&file.authored) {
            continue;
        }
        let relative = file
            .authored
            .strip_prefix(plugin_root)
            .expect("plugin-root file");
        files
            .files
            .insert(relative, file.clone(), renders_markdown(relative), |_| None);
        files.members.push(file);
    }
    Ok(())
}

fn contained_visible(root: &Path, path: &Path) -> Result<Option<PathBuf>, String> {
    let target = contained(root, path)?;
    let relative = target.strip_prefix(root).expect("contained target");
    Ok((!has_hidden_component(relative)).then_some(target))
}

fn contained(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let target = path
        .canonicalize()
        .map_err(|e| format!("cannot resolve {}: {e}", path.display()))?;
    if !target.starts_with(root) {
        return Err(format!(
            "`{}` resolves outside the plugin to `{}`",
            path.display(),
            target.display()
        ));
    }
    Ok(target)
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
