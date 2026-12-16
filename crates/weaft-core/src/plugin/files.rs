//! Discover plugin-root support files before host placement or template rendering.

use crate::companions::{VariantInventory, markdown};
use crate::compile::relative_display;
use crate::diag::{Diagnostic, WeftError};
use crate::fs::{has_hidden_component, walk_companions};
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLP021;

pub(crate) const FOLDERS: [&str; 3] = ["scripts", "shared", "references"];
const ICON_EXTENSIONS: [&str; 5] = ["png", "svg", "jpg", "jpeg", "webp"];

#[derive(Debug, Clone, Default)]
pub struct RootFiles {
    pub files: VariantInventory<PathBuf>,
    /// Plugin-relative authored path.
    pub readme: Option<PathBuf>,
    pub icon: Option<Icon>,
}

#[derive(Debug, Clone)]
pub struct Icon {
    pub source: PathBuf,
    extension: String,
}

impl Icon {
    /// Fill the package's single icon destination from the validated source extension.
    pub fn destination(&self, template: &str) -> PathBuf {
        template.replace("{ext}", &self.extension).into()
    }
}

pub fn renders_markdown(path: &Path) -> bool {
    (path.starts_with("shared") || path.starts_with("references")) && markdown(path)
}

pub fn variant_folder(path: &Path) -> bool {
    FOLDERS.iter().any(|folder| path.starts_with(folder))
}

pub(super) fn discover(
    project: &Path,
    plugin: &str,
    root: &Path,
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

    let mut files = RootFiles::default();
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let path = entry.path();
        if name.starts_with('.') {
            continue;
        }
        if FOLDERS.contains(&name.as_ref())
            && contained(&canonical, &path).map_err(&error)?.is_dir()
        {
            discover_folder(&canonical, root, &path, &mut files.files).map_err(&error)?;
            continue;
        }
        if name == "README.md" {
            let Some(target) = contained_visible(&canonical, &path).map_err(&error)? else {
                continue;
            };
            if target.is_file() {
                files.readme = Some(PathBuf::from(name.as_ref()));
                continue;
            }
        }
        if let Some((stem, ext)) = name.split_once('.') {
            if stem.eq_ignore_ascii_case("icon") {
                let Some(target) = contained_visible(&canonical, &path).map_err(&error)? else {
                    continue;
                };
                let icon =
                    validate_icon(&name, ext, &target, files.icon.as_ref()).map_err(&error)?;
                files.icon = Some(icon);
                continue;
            }
        }
        if matches!(name.as_ref(), "plugin.yaml" | "assets" | "partials")
            || ArtifactKind::from_folder(&name).is_some()
        {
            continue;
        }
        warnings.push(Diagnostic::warning(
            &WLP021,
            format!(
                "plugin `{plugin}`: `{}` is excluded from compiled host packages; recognized entries are kind folders, plugin.yaml, assets/, scripts/, shared/, references/, README.md and icon.<ext>",
                relative_display(project, &path)
            ),
        ));
    }
    Ok(files)
}

fn validate_icon(
    name: &str,
    ext: &str,
    target: &Path,
    previous: Option<&Icon>,
) -> Result<Icon, String> {
    let extension = ext.to_ascii_lowercase();
    if !target.is_file() || !ICON_EXTENSIONS.contains(&extension.as_str()) {
        return Err(format!(
            "`{name}` must be a regular icon file with one of: {}",
            ICON_EXTENSIONS.join(", ")
        ));
    }
    if let Some(previous) = previous {
        return Err(format!(
            "multiple icon files: `{}` and `{name}`",
            previous.source.display()
        ));
    }
    Ok(Icon {
        source: PathBuf::from(name),
        extension,
    })
}

fn discover_folder(
    canonical_root: &Path,
    plugin_root: &Path,
    folder: &Path,
    files: &mut VariantInventory<PathBuf>,
) -> Result<(), String> {
    let walked = walk_companions(canonical_root, folder, false).map_err(|error| match error {
        WeftError::Read { path, source } => format!("cannot read {}: {source}", path.display()),
        error => error.to_string(),
    })?;
    for path in walked.marker_dirs {
        files.check_directory(
            path.strip_prefix(plugin_root)
                .expect("plugin-root directory"),
        );
    }
    for file in walked.files {
        let relative = file
            .authored
            .strip_prefix(plugin_root)
            .expect("plugin-root file");
        files.insert(
            relative,
            relative.to_path_buf(),
            renders_markdown(relative),
            |_| None,
        );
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
