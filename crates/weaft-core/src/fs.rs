//! Filesystem helpers: asset discovery and output-path construction.

use crate::diag::WeftError;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Normalize an empty path to `.` before canonicalization.
pub(crate) fn normalize_root(root: &Path) -> &Path {
    if root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        root
    }
}

/// A discovered asset file, paired with its path relative to the `assets/` dir.
#[derive(Debug, Clone)]
pub struct Asset {
    /// Path relative to the `assets/` directory (e.g. `reference.md`).
    pub relative: PathBuf,
    /// Absolute source path.
    pub absolute: PathBuf,
}

/// The project's `assets/` directory, if it exists.
fn assets_dir(root: &Path) -> Option<PathBuf> {
    let dir = root.join("assets");
    dir.is_dir().then_some(dir)
}

/// List every file under the project's `assets/` directory (recursively).
pub fn list_assets(root: &Path) -> Result<Vec<Asset>, WeftError> {
    let Some(dir) = assets_dir(root) else {
        return Ok(Vec::new());
    };
    walk_assets(&dir, false)
}

/// List assets for publication, reporting failures to inspect or traverse the tree.
pub fn list_assets_strict(root: &Path) -> Result<Vec<Asset>, WeftError> {
    let dir = root.join("assets");
    match std::fs::metadata(&dir) {
        Ok(metadata) if metadata.is_dir() => walk_assets(&dir, true),
        Ok(_) => Ok(Vec::new()),
        Err(source) if source.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(source) => Err(WeftError::Read { path: dir, source }),
    }
}

fn walk_assets(dir: &Path, strict: bool) -> Result<Vec<Asset>, WeftError> {
    let mut out = Vec::new();
    for entry in WalkDir::new(dir) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) if strict => {
                return Err(WeftError::Read {
                    path: error.path().unwrap_or(dir).to_path_buf(),
                    source: error.into(),
                });
            },
            Err(_) => continue,
        };
        if entry.file_type().is_file() {
            let absolute = entry.path().to_path_buf();
            let relative = absolute
                .strip_prefix(dir)
                .unwrap_or(&absolute)
                .to_path_buf();
            out.push(Asset { relative, absolute });
        }
    }
    out.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(out)
}

/// Read an asset's bytes.
pub fn read_bytes(path: &Path) -> Result<Vec<u8>, WeftError> {
    std::fs::read(path).map_err(|source| WeftError::Read {
        path: path.to_path_buf(),
        source,
    })
}

#[derive(Debug, Clone)]
pub struct CompanionFile {
    pub authored: PathBuf,
    pub(crate) target: PathBuf,
}

impl CompanionFile {
    pub fn read_bytes(&self) -> Result<Vec<u8>, WeftError> {
        std::fs::read(&self.target).map_err(|source| companion_read_error(&self.authored, source))
    }
}

#[derive(Debug, Default)]
pub(crate) struct CompanionFiles {
    pub files: Vec<CompanionFile>,
    pub marker_dirs: Vec<PathBuf>,
}

pub(crate) fn companion_files(
    root: &Path,
    owner_root: &Path,
) -> Result<(PathBuf, CompanionFiles), WeftError> {
    let canonical_root = std::fs::canonicalize(normalize_root(root))
        .map_err(|err| companion_read_error(root, err))?;
    let canonical_owner = owner_root
        .canonicalize()
        .map_err(|err| companion_read_error(owner_root, err))?;
    let inventory = walk_companions(&canonical_root, owner_root, canonical_owner, true)?;
    Ok((canonical_root, inventory))
}

pub(crate) fn walk_companions(
    canonical_root: &Path,
    owner_root: &Path,
    canonical_owner: PathBuf,
    skill: bool,
) -> Result<CompanionFiles, WeftError> {
    let mut inventory = CompanionFiles::default();
    if !visible_companion(canonical_root, owner_root, &canonical_owner)? {
        return Ok(inventory);
    }
    let mut dirs = vec![(owner_root.to_path_buf(), canonical_owner, Vec::new())];
    while let Some((dir, canonical_dir, mut ancestors)) = dirs.pop() {
        let entries =
            std::fs::read_dir(&canonical_dir).map_err(|err| companion_read_error(&dir, err))?;
        ancestors.push(canonical_dir);
        let mut entries = entries
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| companion_read_error(&dir, err))?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name();
            if hidden(&name) || (skill && dir == owner_root && name == "SKILL.md") {
                continue;
            }
            let path = dir.join(&name);
            let target = std::fs::canonicalize(entry.path())
                .map_err(|err| companion_read_error(&path, err))?;
            if !visible_companion(canonical_root, &path, &target)? {
                continue;
            }
            let metadata =
                std::fs::metadata(&target).map_err(|err| companion_read_error(&path, err))?;
            if metadata.is_dir() {
                if ancestors.contains(&target) {
                    return Err(companion_read_error(
                        &path,
                        std::io::Error::new(ErrorKind::InvalidData, "companion directory cycle"),
                    ));
                }
                if has_variant_marker(&name) {
                    inventory.marker_dirs.push(path.clone());
                }
                dirs.push((path, target, ancestors.clone()));
            } else if metadata.is_file() {
                if skill && name == "SKILL.md" {
                    return Err(companion_read_error(
                        &path,
                        std::io::Error::new(
                            ErrorKind::InvalidData,
                            "nested SKILL.md in skill directory",
                        ),
                    ));
                }
                inventory.files.push(CompanionFile {
                    authored: path,
                    target,
                });
            }
        }
    }
    inventory.marker_dirs.sort();
    inventory.files.sort_by(|a, b| a.authored.cmp(&b.authored));
    Ok(inventory)
}

fn companion_read_error(path: &Path, source: std::io::Error) -> WeftError {
    WeftError::Read {
        path: path.to_path_buf(),
        source,
    }
}

fn visible_companion(root: &Path, authored: &Path, target: &Path) -> Result<bool, WeftError> {
    target
        .strip_prefix(root)
        .map(|relative| !has_hidden_component(relative))
        .map_err(|_| {
            companion_read_error(
                authored,
                std::io::Error::new(ErrorKind::InvalidData, "resolves outside the unit"),
            )
        })
}

pub(crate) fn has_variant_marker(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes().windows(2).any(|pair| pair == b"##")
}

pub(crate) fn has_hidden_component(path: &Path) -> bool {
    path.iter().any(hidden)
}

fn hidden(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b".")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_assets_dir_yields_empty() {
        let tmp = std::env::temp_dir().join(format!("weaft-fs-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(list_assets(&tmp).unwrap().is_empty());
        drop(std::fs::remove_dir_all(&tmp));
    }
}
