//! Scan-root selection and lexical path relations between the root and its inputs.

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::error::ToolError;

/// Select the nearest Git root, unless the caller chose a root.
pub fn resolve_root(cwd: &Path, root: Option<&Path>) -> Result<PathBuf, ToolError> {
    if let Some(root) = root {
        let root = cwd.join(root);
        let metadata = fs::metadata(&root)
            .map_err(|error| ToolError::io("inspect scan root", &root, &error))?;
        if !metadata.is_dir() {
            return Err(ToolError::new(format!(
                "scan root {} is not a directory",
                root.display()
            )));
        }
        return normalize_input(&root);
    }

    for directory in cwd.ancestors() {
        if has_git_marker(directory)? {
            return Ok(directory.to_owned());
        }
    }
    Ok(cwd.to_owned())
}

/// Cancel parent components without rewriting unrelated installed path segments.
pub(crate) fn normalize_input(path: &Path) -> Result<PathBuf, ToolError> {
    let mut normalized = PathBuf::new();
    for part in path.components() {
        if part != Component::ParentDir {
            normalized.push(part);
            continue;
        }
        if normalized.parent().is_none() {
            continue;
        }

        let metadata = fs::symlink_metadata(&normalized)
            .map_err(|error| ToolError::io("resolve input", path, &error))?;
        let redirects = metadata.is_symlink();
        #[cfg(windows)]
        let redirects = {
            use std::os::windows::fs::MetadataExt;

            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            redirects || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        };
        // Only a redirect on the directory being removed changes its parent.
        if redirects {
            normalized = normalized
                .canonicalize()
                .map_err(|error| ToolError::io("resolve input", path, &error))?;
        }
        normalized.pop();
    }
    Ok(normalized)
}

/// Worktrees use a file where ordinary checkouts use a directory.
pub(super) fn has_git_marker(directory: &Path) -> Result<bool, ToolError> {
    let path = directory.join(".git");
    match fs::metadata(&path) {
        Ok(metadata) => Ok(metadata.is_file() || metadata.is_dir()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(ToolError::io("inspect Git marker", &path, &error)),
    }
}

/// Resolve directory identity while keeping the installed name of an explicit file.
pub(crate) fn root_spelling(
    root: &Path,
    path: &Path,
    file_name: Option<&OsStr>,
    physical_root: &mut Option<PathBuf>,
) -> Result<PathBuf, ToolError> {
    let directory = file_name.and_then(|_| path.parent()).unwrap_or(path);
    if relative_suffix(directory, root).is_some_and(|suffix| suffix.as_os_str().is_empty()) {
        return Ok(path.to_owned());
    }
    let physical_root = match physical_root {
        Some(physical_root) => physical_root,
        None => physical_root.insert(
            root.canonicalize()
                .map_err(|error| ToolError::io("resolve scan root", root, &error))?,
        ),
    };
    let physical_directory = directory
        .canonicalize()
        .map_err(|error| ToolError::io("resolve input directory", directory, &error))?;
    let physical_suffix = relative_suffix(&physical_directory, physical_root);
    if physical_suffix.is_some() && relative_suffix(directory, root) == physical_suffix {
        return Ok(path.to_owned());
    }
    let suffix = match physical_suffix {
        Some(suffix) if suffix.as_os_str().is_empty() => suffix,
        _ => {
            let Some(suffix) = root_alias_suffix(directory, root, physical_root)? else {
                return Ok(path.to_owned());
            };
            suffix
        },
    };
    let mut installed = root.join(suffix);
    if let Some(file_name) = file_name {
        installed.push(file_name);
    }
    Ok(installed)
}

/// Cut the alias prefix while preserving the installed directory names below it.
pub(super) fn root_alias_suffix<'a>(
    directory: &'a Path,
    root: &Path,
    physical_root: &Path,
) -> Result<Option<&'a Path>, ToolError> {
    for ancestor in directory.ancestors().skip(1) {
        if relative_suffix(ancestor, root).is_some_and(|suffix| suffix.as_os_str().is_empty()) {
            break;
        }
        let resolved = ancestor
            .canonicalize()
            .map_err(|error| ToolError::io("resolve input directory", ancestor, &error))?;
        if relative_suffix(&resolved, physical_root)
            .is_some_and(|suffix| suffix.as_os_str().is_empty())
        {
            return Ok(relative_suffix(directory, ancestor));
        }
    }
    Ok(None)
}

/// Find the longest common absolute prefix on this volume.
pub(super) fn shared_prefix<'a>(
    root: &'a Path,
    path: &'a Path,
) -> Result<(&'a Path, &'a Path), ToolError> {
    for ancestor in root.ancestors().filter(|ancestor| ancestor.is_absolute()) {
        if let Some(relative) = relative_suffix(path, ancestor) {
            return Ok((ancestor, relative));
        }
    }
    Err(ToolError::new(format!(
        "input {} cannot be made relative to scan root {}",
        path.display(),
        root.display()
    )))
}

/// Compare lexical paths without treating Windows prefix spelling as identity.
pub(super) fn relative_suffix<'a>(path: &'a Path, base: &Path) -> Option<&'a Path> {
    let relative = path.strip_prefix(base).ok();
    #[cfg(windows)]
    let relative = relative.or_else(|| strip_verbatim_prefix(path, base));
    relative
}

/// Canonicalization can switch Windows drive and UNC paths to verbatim form.
#[cfg(windows)]
pub(super) fn strip_verbatim_prefix<'a>(path: &'a Path, base: &Path) -> Option<&'a Path> {
    use std::path::Prefix::{Disk, UNC, VerbatimDisk, VerbatimUNC};

    let mut path = path.components();
    let mut base = base.components();
    let (Component::Prefix(path_volume), Component::Prefix(base_volume)) =
        (path.next()?, base.next()?)
    else {
        return None;
    };
    let same_volume = match (path_volume.kind(), base_volume.kind()) {
        (Disk(left), VerbatimDisk(right)) | (VerbatimDisk(left), Disk(right)) => left == right,
        (UNC(left_server, left_share), VerbatimUNC(right_server, right_share))
        | (VerbatimUNC(left_server, left_share), UNC(right_server, right_share)) => {
            left_server == right_server && left_share == right_share
        },
        _ => false,
    };
    if !same_volume || !base.all(|part| path.next() == Some(part)) {
        return None;
    }
    Some(path.as_path())
}

/// Keep explicit paths outside the root representable with parent components.
pub(crate) fn relative_path(root: &Path, path: &Path) -> Result<PathBuf, ToolError> {
    let (base, suffix) = shared_prefix(root, path)?;
    let mut relative = PathBuf::new();
    for _ in root.ancestors().take_while(|parent| *parent != base) {
        relative.push("..");
    }
    relative.push(suffix);
    Ok(relative)
}

/// Use slash separators without treating Unix backslashes as separators.
pub(crate) fn slash_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::ParentDir | Component::Normal(_) => {
                Some(component.as_os_str().to_string_lossy())
            },
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}
