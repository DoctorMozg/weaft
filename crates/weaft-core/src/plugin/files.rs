//! Discover plugin-root support files before host placement or template rendering.

use crate::companions::{VariantInventory, markdown, variant_path};
use crate::compile::relative_display;
use crate::diag::{Diagnostic, WeftError};
use crate::fs::{CompanionFile, has_hidden_component, walk_companions};
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLP021;

const FOLDERS: [&str; 3] = ["scripts", "shared", "references"];
const ICON_EXTENSIONS: [&str; 5] = ["png", "svg", "jpg", "jpeg", "webp"];

#[derive(Debug, Clone, Default)]
pub struct RootFiles {
    pub files: VariantInventory<CompanionFile>,
    pub(crate) members: Vec<CompanionFile>,
    pub readme: Option<CompanionFile>,
    pub icon: Option<Icon>,
}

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

#[derive(Debug, Clone)]
pub struct Icon {
    pub source: CompanionFile,
    extension: String,
}

impl Icon {
    /// Fill the package's single icon destination from the validated source extension.
    pub fn destination(&self, template: &str) -> PathBuf {
        template.replace("{ext}", &self.extension).into()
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
        if FOLDERS.contains(&name.as_ref()) {
            let target = contained(&canonical, &path).map_err(&error)?;
            if target.is_dir() {
                discover_folder(&canonical, root, &path, target, &mut files).map_err(&error)?;
                continue;
            }
        }
        if is_readme(&name) || icon_extension(&name).is_some() {
            let Some(target) = contained_visible(&canonical, &path).map_err(&error)? else {
                continue;
            };
            let file = CompanionFile {
                authored: path.clone(),
                target,
            };
            if let Some(ext) = icon_extension(&name) {
                files.icon =
                    Some(validate_icon(&name, ext, file, files.icon.as_ref()).map_err(&error)?);
                continue;
            }
            if file.target.is_file() {
                files.add_readme(file, &name).map_err(&error)?;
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
                "plugin `{plugin}`: `{}` is excluded from compiled host packages; recognized entries are kind folders, plugin.yaml, assets/, scripts/, shared/, references/, README.md or README.md.j2 and icon.<ext>",
                relative_display(project, &path)
            ),
        ));
    }
    Ok(files)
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
mod tests {
    use super::*;
    use crate::plugin::test_support::Tree;

    fn discover_in(tree: &Tree) -> Result<RootFiles, WeftError> {
        discover(
            tree.root(),
            "alpha",
            &tree.root().join("plugins/alpha"),
            &mut Vec::new(),
        )
    }

    #[test]
    fn readme_variants_other_than_the_template_form_are_rejected() {
        let rejection = "README variants must use README.md##<host-id>.j2";
        let cases = [
            ("README##codex.j2", vec![("README##codex.j2", rejection)]),
            ("README.md##codex.j2", Vec::new()),
        ];
        for (name, expected) in cases {
            let tree = Tree::collection("files-readme-variant", "");
            tree.file(&format!("plugins/alpha/{name}"), "x");
            let files = discover_in(&tree).unwrap();
            let rejected: Vec<_> = files
                .files
                .errors
                .iter()
                .map(|e| (e.authored.to_str().unwrap(), e.reason.as_str()))
                .collect();
            assert_eq!(rejected, expected, "{name}");
        }
    }

    #[test]
    fn literal_and_template_readme_together_are_a_config_error() {
        let tree = Tree::collection("files-readme-both", "");
        tree.file("plugins/alpha/README.md", "literal")
            .file("plugins/alpha/README.md.j2", "template");
        let err = discover_in(&tree).unwrap_err();
        assert_eq!(
            err.to_string(),
            "plugin `alpha`: choose either README.md or README.md.j2"
        );
    }
}
