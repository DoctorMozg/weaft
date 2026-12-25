use super::paths::{has_hidden_component, hidden, normalize_root};
use crate::diag::WeftError;
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use weaft_hosts::variants::has_variant_marker;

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
    pub rejected: RejectedSubtrees,
}

pub(crate) const NESTED_SKILL_ERROR: &str = "nested SKILL.md in skill directory";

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

#[derive(Debug, Default)]
pub(crate) struct RejectedSubtrees {
    targets: BTreeMap<PathBuf, PathBuf>,
    authored: BTreeMap<PathBuf, PathBuf>,
    /// Directories rejected for nested `SKILL.md`, with ancestor chains for cycle-safe probing.
    dirs: Vec<(PathBuf, PathBuf, Vec<PathBuf>)>,
    /// Safe files disqualified only because a nested `SKILL.md` sits in their subtree or target.
    pub(crate) pruned_files: Vec<CompanionFile>,
}

impl RejectedSubtrees {
    fn record(
        &mut self,
        authored: PathBuf,
        target: PathBuf,
        marker: PathBuf,
        ancestors: Vec<PathBuf>,
    ) {
        self.targets
            .entry(target.clone())
            .or_insert_with(|| marker.clone());
        self.authored.insert(authored.clone(), marker);
        self.dirs.push((authored, target, ancestors));
    }

    fn target_marker(&self, target: &Path) -> Option<&PathBuf> {
        target.ancestors().find_map(|dir| self.targets.get(dir))
    }

    pub(crate) fn marker(&self, authored: &Path, target: &Path) -> Option<&Path> {
        authored
            .ancestors()
            .find_map(|dir| self.authored.get(dir))
            .or_else(|| self.target_marker(target))
            .map(PathBuf::as_path)
    }

    fn prune(
        mut self,
        canonical_root: &Path,
        inventory: &mut CompanionFiles,
        aliases: Vec<(PathBuf, PathBuf)>,
    ) {
        if self.targets.is_empty() {
            return;
        }
        let rejected_aliases: BTreeMap<_, _> = aliases
            .into_iter()
            .filter_map(|(path, target)| {
                self.target_marker(&target)
                    .map(|marker| (path, marker.clone()))
            })
            .collect();
        let under_rejected_alias = |path: &Path| {
            path.ancestors()
                .any(|dir| rejected_aliases.contains_key(dir))
        };
        // An alias can be visited on either side of the rejection in traversal order.
        let mut kept = Vec::with_capacity(inventory.files.len());
        for file in inventory.files.drain(..) {
            if self.target_marker(&file.target).is_none() && !under_rejected_alias(&file.authored) {
                kept.push(file);
            } else {
                self.pruned_files.push(file);
            }
        }
        inventory.files = kept;
        inventory
            .marker_dirs
            .retain(|path| !path.parent().is_some_and(under_rejected_alias));
        for (alias, marker) in rejected_aliases {
            self.authored.entry(alias).or_insert(marker);
        }
        let dirs = std::mem::take(&mut self.dirs);
        collect_rejected_files(canonical_root, dirs, &mut self.pruned_files);
        inventory.rejected = self;
    }
}

/// Collect safe files inside rejected nested-`SKILL.md` subtrees without raising new walk errors.
/// Token probing inspects these so a skipped role dispatch cannot disappear silently.
fn collect_rejected_files(
    canonical_root: &Path,
    mut stack: Vec<(PathBuf, PathBuf, Vec<PathBuf>)>,
    pruned: &mut Vec<CompanionFile>,
) {
    while let Some((dir, canonical_dir, ancestors)) = stack.pop() {
        let Ok(entries) = companion_entries(&dir, &canonical_dir) else {
            continue;
        };
        for entry in entries {
            let name = entry.file_name();
            if hidden(&name) {
                continue;
            }
            let path = dir.join(&name);
            let entry_path = entry.path();
            let Ok(Some((target, metadata))) =
                checked_companion(canonical_root, &path, &entry_path, &ancestors)
            else {
                continue;
            };
            if metadata.is_dir() {
                let mut next = ancestors.clone();
                next.push(target.clone());
                stack.push((path, target, next));
            } else if metadata.is_file() && name != "SKILL.md" {
                pruned.push(CompanionFile {
                    authored: path,
                    target,
                });
            }
        }
    }
    pruned.sort_by(|a, b| a.authored.cmp(&b.authored));
    pruned.dedup_by(|a, b| a.authored == b.authored);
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
    let mut aliases = Vec::new();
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
                if skill && target != entry_path {
                    aliases.push((path.clone(), target.clone()));
                }
                dirs.push((path, target, ancestors.clone()));
            } else if metadata.is_file() {
                if skill && name == "SKILL.md" {
                    on_error(invalid_companion(&path, NESTED_SKILL_ERROR))?;
                    // A nested skill disqualifies the whole directory, queued children included.
                    rejected.record(dir, canonical_dir, path, ancestors);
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
    rejected.prune(canonical_root, &mut inventory, aliases);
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

#[cfg(test)]
#[path = "companion_walk_tests.rs"]
mod tests;
