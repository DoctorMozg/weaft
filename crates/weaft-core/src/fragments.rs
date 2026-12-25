//! The project's `fragments/` folder: root containment check and file listing.

use crate::diag::WeftError;
use crate::fs::{normalize_root, project_relative, relative_display};
use crate::variants::VariantInventory;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub(crate) fn check_fragment_root(project_root: &Path, contained: bool) -> std::io::Result<()> {
    let fragments = project_root.join("fragments");
    if !contained || !fragments.is_symlink() {
        return Ok(());
    }
    let root = std::fs::canonicalize(normalize_root(project_root))?;
    let target = std::fs::canonicalize(fragments).map_err(|source| {
        std::io::Error::new(
            source.kind(),
            format!(
                "`fragments` is a symlink that cannot be resolved inside the project: {source}"
            ),
        )
    })?;
    if !target.starts_with(root) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "resolves outside the project: `fragments`",
        ));
    }
    Ok(())
}

pub(crate) fn fragment_files(project_root: &Path) -> Result<Vec<(String, PathBuf)>, WeftError> {
    let fragments_dir = project_root.join("fragments");
    let mut files = Vec::new();
    if !fragments_dir.is_dir() {
        return Ok(files);
    }
    for entry in WalkDir::new(&fragments_dir).sort_by_file_name() {
        let entry = entry.map_err(|source| WeftError::Read {
            path: source
                .path()
                .map_or_else(|| fragments_dir.clone(), Path::to_path_buf),
            source: source.into(),
        })?;
        if entry.file_type().is_file() {
            let path = entry.into_path();
            files.push((relative_display(project_root, &path), path));
        }
    }
    Ok(files)
}

pub(crate) fn checked_fragments(
    root: &Path,
    contained: bool,
) -> Result<VariantInventory<PathBuf>, WeftError> {
    check_fragment_root(root, contained).map_err(|source| WeftError::Read {
        path: root.join("fragments"),
        source,
    })?;
    fragment_variants(root)
}

pub(crate) fn fragment_variants(root: &Path) -> Result<VariantInventory<PathBuf>, WeftError> {
    let mut fragments = VariantInventory::default();
    for (_, path) in fragment_files(root)? {
        let name = project_relative(root, &path).to_path_buf();
        fragments.insert(&name, path, true, |_| None);
    }
    Ok(fragments)
}
