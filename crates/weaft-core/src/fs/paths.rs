use crate::diag::WeftError;
use std::fs::FileType;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Normalize an empty path to `.` before canonicalization.
pub(crate) fn normalize_root(root: &Path) -> &Path {
    if root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        root
    }
}

/// Match `minijinja::path_loader`'s path join rules without broadening accepted template paths.
pub(crate) fn safe_join(base: &Path, template: &str) -> Option<PathBuf> {
    let mut rv = base.to_path_buf();
    for segment in template.split('/') {
        if segment.starts_with('.') || segment.contains('\\') {
            return None;
        }
        rv.push(segment);
    }
    Some(rv)
}

/// `path` relative to `root`, with `/` separators.
pub(crate) fn relative_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn project_relative<'a>(root: &Path, path: &'a Path) -> &'a Path {
    path.strip_prefix(root)
        .expect("unit paths are under the project root")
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

/// Each entry directly inside `dir`, unsorted, with its own type (links are not followed). An entry
/// that cannot be read is an error, so a source file never goes missing without a word.
pub(crate) fn entries(dir: &Path) -> Result<Vec<(PathBuf, FileType)>, WeftError> {
    let unreadable = |source| WeftError::Read {
        path: dir.to_path_buf(),
        source,
    };
    std::fs::read_dir(dir)
        .map_err(unreadable)?
        .map(|entry| {
            let entry = entry.map_err(unreadable)?;
            let kind = entry.file_type().map_err(unreadable)?;
            Ok((entry.path(), kind))
        })
        .collect()
}

/// Whether `path` leads to a file. Unlike [`Path::is_file`], a failed lookup is an error unless
/// nothing is there.
pub(crate) fn is_file(path: &Path) -> Result<bool, WeftError> {
    match std::fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(source) if source.kind() == ErrorKind::NotFound => Ok(false),
        Err(source) => Err(WeftError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Every immediate subdirectory of `dir`, sorted. A missing directory yields none; an unreadable
/// one is a [`WeftError::Read`].
pub(crate) fn subdirectories(dir: &Path) -> Result<Vec<PathBuf>, WeftError> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut subdirs: Vec<PathBuf> = entries(dir)?
        .into_iter()
        .filter(|(_, kind)| kind.is_dir())
        .map(|(path, _)| path)
        .collect();
    subdirs.sort();
    Ok(subdirs)
}

pub(crate) fn read(path: &Path) -> Result<String, WeftError> {
    std::fs::read_to_string(path).map_err(|source| WeftError::Read {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn has_hidden_component(path: &Path) -> bool {
    path.iter().any(hidden)
}

pub(super) fn hidden(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b".")
}
