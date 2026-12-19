//! Filesystem helpers: asset discovery and output-path construction.

use crate::diag::WeftError;
use std::collections::BTreeSet;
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

#[derive(Debug)]
pub(crate) struct CompanionWalk {
    pub canonical_unit: PathBuf,
    pub inventory: CompanionFiles,
    pub errors: Vec<WeftError>,
}

pub(crate) fn companion_files(root: &Path, owner_root: &Path) -> Result<CompanionWalk, WeftError> {
    let canonical_root = std::fs::canonicalize(normalize_root(root))
        .map_err(|err| companion_read_error(root, err))?;
    let canonical_owner = owner_root
        .canonicalize()
        .map_err(|err| companion_read_error(owner_root, err))?;
    let mut errors = Vec::new();
    let inventory = walk_checked(
        &canonical_root,
        owner_root,
        canonical_owner,
        true,
        |error| {
            errors.push(error);
            Ok(())
        },
    )?;
    Ok(CompanionWalk {
        canonical_unit: canonical_root,
        inventory,
        errors,
    })
}

pub(crate) fn walk_companions(
    canonical_root: &Path,
    owner_root: &Path,
    canonical_owner: PathBuf,
    skill: bool,
) -> Result<CompanionFiles, WeftError> {
    walk_checked(canonical_root, owner_root, canonical_owner, skill, Err)
}

#[derive(Default)]
struct RejectedSubtrees {
    targets: BTreeSet<PathBuf>,
    aliases: Vec<(PathBuf, PathBuf)>,
}

impl RejectedSubtrees {
    fn track_alias(&mut self, skill: bool, path: &Path, target: &Path, entry_path: &Path) {
        if skill && target != entry_path {
            self.aliases
                .push((path.to_path_buf(), target.to_path_buf()));
        }
    }

    fn prune(&self, inventory: &mut CompanionFiles) {
        if self.targets.is_empty() {
            return;
        }
        let rejected_target =
            |target: &Path| target.ancestors().any(|dir| self.targets.contains(dir));
        let rejected_aliases: BTreeSet<_> = self
            .aliases
            .iter()
            .filter(|(_, target)| rejected_target(target))
            .map(|(path, _)| path.as_path())
            .collect();
        let under_rejected_alias =
            |path: &Path| path.ancestors().any(|dir| rejected_aliases.contains(dir));
        // An alias can be visited on either side of the rejection in traversal order.
        inventory
            .files
            .retain(|file| !rejected_target(&file.target) && !under_rejected_alias(&file.authored));
        inventory
            .marker_dirs
            .retain(|path| !path.parent().is_some_and(under_rejected_alias));
    }
}

fn companion_entries(
    dir: &Path,
    canonical_dir: &Path,
) -> Result<Vec<std::fs::DirEntry>, WeftError> {
    let mut entries = canonical_dir
        .read_dir()
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|error| companion_read_error(dir, error))?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    Ok(entries)
}

fn walk_checked(
    canonical_root: &Path,
    owner_root: &Path,
    canonical_owner: PathBuf,
    skill: bool,
    mut on_error: impl FnMut(WeftError) -> Result<(), WeftError>,
) -> Result<CompanionFiles, WeftError> {
    let mut inventory = CompanionFiles::default();
    if !visible_companion(canonical_root, owner_root, &canonical_owner)? {
        return Ok(inventory);
    }
    let mut rejected = RejectedSubtrees::default();
    let mut dirs = vec![(owner_root.to_path_buf(), canonical_owner, Vec::new())];
    'directories: while let Some((dir, canonical_dir, mut ancestors)) = dirs.pop() {
        if dir != owner_root && dir.file_name().is_some_and(has_variant_marker) {
            inventory.marker_dirs.push(dir.clone());
        }
        let entries = match companion_entries(&dir, &canonical_dir) {
            Ok(entries) => entries,
            Err(error) => {
                on_error(error)?;
                continue;
            },
        };
        ancestors.push(canonical_dir.clone());
        let (file_start, dir_start) = (inventory.files.len(), dirs.len());
        for entry in entries {
            let name = entry.file_name();
            if hidden(&name) || (skill && dir == owner_root && name == "SKILL.md") {
                continue;
            }
            let path = dir.join(&name);
            let entry_path = entry.path();
            let (target, metadata) =
                match checked_companion(canonical_root, &path, &entry_path, &ancestors) {
                    Ok(Some(checked)) => checked,
                    Ok(None) => continue,
                    Err(error) => {
                        on_error(error)?;
                        continue;
                    },
                };
            if metadata.is_dir() {
                rejected.track_alias(skill, &path, &target, &entry_path);
                dirs.push((path, target, ancestors.clone()));
            } else if metadata.is_file() {
                if skill && name == "SKILL.md" {
                    on_error(invalid_companion(
                        &path,
                        "nested SKILL.md in skill directory",
                    ))?;
                    // A nested skill disqualifies the whole directory, including its queued children.
                    rejected.targets.insert(canonical_dir);
                    inventory.files.truncate(file_start);
                    dirs.truncate(dir_start);
                    continue 'directories;
                }
                inventory.files.push(CompanionFile {
                    authored: path,
                    target,
                });
            }
        }
    }
    rejected.prune(&mut inventory);
    inventory.marker_dirs.sort();
    inventory.files.sort_by(|a, b| a.authored.cmp(&b.authored));
    Ok(inventory)
}

fn checked_companion(
    root: &Path,
    authored: &Path,
    path: &Path,
    ancestors: &[PathBuf],
) -> Result<Option<(PathBuf, std::fs::Metadata)>, WeftError> {
    let target = path
        .canonicalize()
        .map_err(|error| companion_read_error(authored, error))?;
    if !visible_companion(root, authored, &target)? {
        return Ok(None);
    }
    let metadata =
        std::fs::metadata(&target).map_err(|error| companion_read_error(authored, error))?;
    if metadata.is_dir() && ancestors.contains(&target) {
        return Err(invalid_companion(authored, "companion directory cycle"));
    }
    Ok(Some((target, metadata)))
}

fn companion_read_error(path: &Path, source: std::io::Error) -> WeftError {
    WeftError::Read {
        path: path.to_path_buf(),
        source,
    }
}

fn invalid_companion(path: &Path, reason: &'static str) -> WeftError {
    companion_read_error(path, std::io::Error::new(ErrorKind::InvalidData, reason))
}

fn visible_companion(root: &Path, authored: &Path, target: &Path) -> Result<bool, WeftError> {
    target
        .strip_prefix(root)
        .map(|relative| !has_hidden_component(relative))
        .map_err(|_| invalid_companion(authored, "resolves outside the unit"))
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

    // BEGIN D13 TOKEN COMPANION PROBE FS FIXTURES
    #[test]
    fn strict_companion_walk_preserves_directory_failure_order() {
        use crate::plugin::test_support::Tree;

        let tree = Tree::new("strict-companion-failure-order", "");
        tree.file("skills/check/a-early/SKILL.md", "nested")
            .file("skills/check/m-usable/notes.md", "independent")
            .file("skills/check/z-late/SKILL.md", "nested");
        let root = tree.root().canonicalize().unwrap();
        let owner = tree.root().join("skills/check");
        for path in ["z-late/SKILL.md", "a-early/SKILL.md"] {
            let error =
                walk_companions(&root, &owner, owner.canonicalize().unwrap(), true).unwrap_err();
            let WeftError::Read {
                path: found,
                source,
            } = error
            else {
                panic!("unexpected companion walk error: {error:?}");
            };
            assert_eq!(found, owner.join(path));
            assert_eq!(source.kind(), ErrorKind::InvalidData);
            assert_eq!(source.to_string(), "nested SKILL.md in skill directory");
            std::fs::remove_file(found).unwrap();
        }
        let inventory =
            walk_companions(&root, &owner, owner.canonicalize().unwrap(), true).unwrap();
        let files: Vec<_> = inventory
            .files
            .into_iter()
            .map(|file| file.authored)
            .collect();
        assert_eq!(files, [owner.join("m-usable/notes.md")]);
    }
    // END D13 TOKEN COMPANION PROBE FS FIXTURES
}
