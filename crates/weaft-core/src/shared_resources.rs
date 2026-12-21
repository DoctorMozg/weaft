//! Collection-level sources mounted under each recipient's package `shared/`.

use crate::companions::VariantInventory;
use crate::compile::relative_display;
use crate::diag::{Diagnostic, WeftError};
use crate::fs::{CompanionFile, has_hidden_component};
use crate::plugin::{discover::ROOT_SOURCES, files::renders_markdown};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const DESTINATION: &str = "shared";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedResourceDecl {
    pub from: String,
    pub plugins: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SharedResource {
    pub root: PathBuf,
    pub from: String,
    pub plugins: Vec<String>,
    /// Inventory paths are relative to the declared directory.
    pub files: VariantInventory<CompanionFile>,
    pub(crate) members: Vec<CompanionFile>,
}

impl SharedResource {
    pub fn serves(&self, plugin: &str) -> bool {
        self.plugins.iter().any(|name| name == plugin)
    }

    pub fn diagnostics<'a>(
        &'a self,
        project_root: &Path,
        host: Option<&'static str>,
    ) -> impl Iterator<Item = Diagnostic> + 'a {
        let prefix = self
            .root
            .strip_prefix(project_root)
            .unwrap_or(&self.root)
            .to_path_buf();
        self.files.diagnostics_at(prefix, None, host)
    }
}

impl SharedResourceDecl {
    pub(crate) fn error(&self, message: impl Into<String>) -> WeftError {
        WeftError::SharedResource {
            from: self.from.clone(),
            message: message.into(),
        }
    }

    fn source_path(&self) -> Result<&Path, WeftError> {
        let path = Path::new(&self.from);
        let has_drive_prefix = self.from.as_bytes().get(1) == Some(&b':');
        if path.is_absolute()
            || has_drive_prefix
            || self.from.contains('\\')
            || self
                .from
                .split('/')
                .any(|part| part.is_empty() || part.starts_with('.'))
        {
            return Err(
                self.error("must be a project-relative path without hidden or empty components")
            );
        }
        Ok(path)
    }

    fn check_recipients(&self, plugin_names: &[&str]) -> Result<(), WeftError> {
        if self.plugins.is_empty() {
            return Err(self.error("`plugins` must list at least one plugin"));
        }
        let mut seen = BTreeSet::new();
        for name in &self.plugins {
            if !plugin_names.contains(&name.as_str()) {
                return Err(self.error(format!("unknown plugin `{name}`")));
            }
            if !seen.insert(name) {
                return Err(self.error(format!("plugin `{name}` is listed twice")));
            }
        }
        Ok(())
    }
}

pub(crate) fn load(
    project_root: &Path,
    plugins_dir: &Path,
    declarations: &[SharedResourceDecl],
    plugin_names: &[&str],
) -> Result<Vec<SharedResource>, WeftError> {
    if declarations.is_empty() {
        return Ok(Vec::new());
    }
    let plugins_path = plugins_dir
        .strip_prefix(project_root)
        .unwrap_or(plugins_dir);
    let reserved = [
        plugins_path,
        Path::new("assets"),
        Path::new("fragments"),
        Path::new("weaft.yaml"),
    ]
    .into_iter()
    .chain(ROOT_SOURCES.into_iter().map(Path::new))
    .collect::<Vec<_>>();
    let canonical_plugins = canonicalize(plugins_dir)?;
    let mut canonical_sources = Vec::new();
    let mut resources: Vec<SharedResource> = Vec::with_capacity(declarations.len());
    for decl in declarations {
        let path = decl.source_path()?;
        if let Some(reserved) = reserved.iter().find(|reserved| overlaps(path, reserved)) {
            return Err(decl.error(format!(
                "overlaps reserved path `{}`",
                relative_display(Path::new(""), reserved)
            )));
        }
        if let Some(previous) = resources
            .iter()
            .find(|entry| overlaps(path, Path::new(&entry.from)))
        {
            return Err(decl.error(format!(
                "overlaps shared_resources entry `{}`; combine recipients into one entry",
                previous.from
            )));
        }
        decl.check_recipients(plugin_names)?;
        validate_prefix(project_root, path, decl)?;
        let canonical = canonicalize(&project_root.join(path))?;
        if overlaps(&canonical, &canonical_plugins) {
            return Err(decl.error(format!(
                "overlaps reserved path `{}`",
                relative_display(project_root, plugins_dir)
            )));
        }
        if let Some(index) = canonical_sources
            .iter()
            .position(|previous: &PathBuf| overlaps(&canonical, previous))
        {
            return Err(decl.error(format!(
                "overlaps shared_resources entry `{}`; combine recipients into one entry",
                resources[index].from
            )));
        }
        resources.push(discover(project_root, path, decl)?);
        canonical_sources.push(canonical);
    }
    Ok(resources)
}

fn overlaps(one: &Path, other: &Path) -> bool {
    #[cfg(windows)]
    let (one_folded, other_folded) = (
        PathBuf::from(one.to_string_lossy().to_lowercase()),
        PathBuf::from(other.to_string_lossy().to_lowercase()),
    );
    #[cfg(windows)]
    let (one, other) = (one_folded.as_path(), other_folded.as_path());
    one.starts_with(other) || other.starts_with(one)
}

fn canonicalize(path: &Path) -> Result<PathBuf, WeftError> {
    path.canonicalize().map_err(|source| WeftError::Read {
        path: path.to_path_buf(),
        source,
    })
}

fn validate_prefix(
    project_root: &Path,
    path: &Path,
    decl: &SharedResourceDecl,
) -> Result<(), WeftError> {
    let mut prefix = project_root.to_path_buf();
    for segment in path {
        prefix.push(segment);
        let metadata = match fs::symlink_metadata(&prefix) {
            Ok(metadata) => metadata,
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                return Err(decl.error("does not exist or is not a directory"));
            },
            Err(source) => {
                return Err(WeftError::Read {
                    path: prefix,
                    source,
                });
            },
        };
        if is_link(&metadata) {
            return Err(decl.error(format!(
                "has a link at `{}`",
                relative_display(project_root, &prefix)
            )));
        }
        if !metadata.is_dir() {
            return Err(decl.error("does not exist or is not a directory"));
        }
    }
    Ok(())
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x0400;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

fn discover(
    project_root: &Path,
    path: &Path,
    decl: &SharedResourceDecl,
) -> Result<SharedResource, WeftError> {
    let root = project_root.join(path);
    let mut files = VariantInventory::default();
    let mut members = Vec::new();
    for entry in WalkDir::new(&root)
        .follow_links(false)
        .follow_root_links(false)
        .min_depth(1)
        .sort_by_file_name()
    {
        let io_error = |error: walkdir::Error| {
            let path = error.path().unwrap_or(&root).to_path_buf();
            let source = error
                .into_io_error()
                .unwrap_or_else(|| io::Error::other("invalid directory traversal"));
            WeftError::Read { path, source }
        };
        let entry = entry.map_err(io_error)?;
        let authored = entry.path();
        let metadata = shared_member_metadata(project_root, authored, decl)?;
        let relative = authored
            .strip_prefix(&root)
            .expect("entry under shared root");
        if has_hidden_component(relative) {
            continue;
        }
        if metadata.is_dir() {
            files.check_directory(relative);
            continue;
        }
        let target = canonicalize(authored)?;
        let file = CompanionFile {
            authored: authored.to_path_buf(),
            target,
        };
        let logical = Path::new(DESTINATION).join(relative);
        files.insert(relative, file.clone(), renders_markdown(&logical), |_| None);
        members.push(file);
    }
    if members.is_empty() {
        return Err(decl.error("contains no visible files"));
    }
    Ok(SharedResource {
        root,
        from: decl.from.clone(),
        plugins: decl.plugins.clone(),
        files,
        members,
    })
}

fn shared_member_metadata(
    project_root: &Path,
    authored: &Path,
    decl: &SharedResourceDecl,
) -> Result<Metadata, WeftError> {
    let metadata = fs::symlink_metadata(authored).map_err(|source| WeftError::Read {
        path: authored.to_path_buf(),
        source,
    })?;
    let problem = if is_link(&metadata) {
        "has a link"
    } else if !metadata.is_dir() && !metadata.is_file() {
        "has a non-regular member"
    } else {
        return Ok(metadata);
    };
    Err(decl.error(format!(
        "{problem} at `{}`",
        relative_display(project_root, authored)
    )))
}
