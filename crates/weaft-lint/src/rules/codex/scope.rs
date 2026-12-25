//! The directories a Codex scan covers.

use crate::context::Context;
use crate::file_kind::CODEX_DOCS;
use crate::rules::codex::CONFIG;
use crate::rules::plain_files::excluded;
use crate::walk;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::fs;
use std::path::{Path, PathBuf};

/// Filesystem paths eligible for reporting, separate from inherited chain paths.
pub(crate) struct Scope<'a> {
    ctx: &'a Context,
    /// Whether each directory has been traversed with host-layout exemptions.
    pub(crate) directories: BTreeMap<PathBuf, bool>,
    pub(crate) files: BTreeSet<&'a Path>,
}

impl<'a> Scope<'a> {
    /// Reuse the installed spelling of checked files and find directories for fallback discovery.
    pub(crate) fn new(ctx: &'a Context, cwd: &Path, inputs: &[PathBuf]) -> Self {
        let mut directories = BTreeMap::new();
        let files = ctx
            .files
            .iter()
            .map(|file| file.abs.as_path())
            .chain(ctx.unreadable_candidates.paths.iter().map(PathBuf::as_path))
            .collect();
        if let Some(scope) = &ctx.emitted {
            directories.extend(scope.directories.iter().cloned().map(|path| (path, false)));
        } else if inputs.is_empty() {
            collect_directories(ctx, &ctx.root, &mut directories);
        } else {
            let mut physical_root = None;
            for input in inputs {
                let input = cwd.join(input);
                if !input.is_dir() {
                    continue;
                }
                let Ok(path) = walk::normalize_input(&input) else {
                    continue;
                };
                let Ok(installed) = walk::root_spelling(&ctx.root, &path, None, &mut physical_root)
                else {
                    continue;
                };
                collect_directories(ctx, &installed, &mut directories);
            }
        }
        Self {
            ctx,
            directories,
            files,
        }
    }

    /// Track which endpoints have a checked file even with project docs disabled.
    pub(crate) fn endpoints(&self) -> BTreeMap<PathBuf, bool> {
        let mut endpoints: BTreeMap<_, _> = self
            .directories
            .keys()
            .map(|path| (path.clone(), false))
            .collect();
        for file in &self.files {
            if let Some(parent) = file.parent() {
                endpoints.insert(parent.to_owned(), true);
                if file.ends_with(CONFIG) {
                    if let Some(project) = parent.parent() {
                        endpoints.insert(project.to_owned(), true);
                    }
                }
            }
        }
        endpoints
    }

    /// A fallback may belong to the ordinary walk or be explicitly named.
    pub(crate) fn includes(&self, path: &Path) -> bool {
        self.files.contains(path)
            || path
                .parent()
                .is_some_and(|parent| self.directories.contains_key(parent))
    }

    /// An explicitly named instruction selects its directory regardless of the winning name.
    pub(crate) fn selects(&self, directory: &Path, fallback_names: &[String]) -> bool {
        self.directories.contains_key(directory)
            || self.files.contains(directory.join(CONFIG).as_path())
            || CODEX_DOCS
                .into_iter()
                .map(|(name, _)| name)
                .chain(valid_fallbacks(fallback_names))
                .any(|name| self.files.contains(directory.join(name).as_path()))
    }

    /// The root-relative spelling of `path` when the scan reports on it.
    pub(crate) fn visible_path(&self, path: &Path) -> Option<String> {
        report_path(&self.ctx.root, path).filter(|rel| self.reports(self.ctx, path, rel))
    }

    /// A configured fallback can belong to Codex even when its probe is skipped.
    pub(crate) fn claim_fallbacks(
        &self,
        claimed: &mut BTreeSet<String>,
        directories: &[&Path],
        names: &[String],
    ) {
        let pending = &self.ctx.unreadable_candidates.pending_fallbacks;
        if pending.is_empty() || names.is_empty() {
            return;
        }
        for directory in directories {
            for name in valid_fallbacks(names) {
                let path = directory.join(name);
                if self.includes(&path) {
                    if let Some(rel) = self
                        .visible_path(&path)
                        .filter(|rel| pending.contains_key(rel))
                    {
                        claimed.insert(rel);
                    }
                }
            }
        }
    }

    /// Ordinary discovery already admits explicitly named files through walk exclusions.
    pub(crate) fn reports(&self, ctx: &Context, path: &Path, relative: &str) -> bool {
        // Unsupported layouts can supply chain bytes without being report endpoints.
        if ctx.emitted.as_ref().is_some_and(|emitted| {
            emitted
                .skipped
                .binary_search_by_key(&relative, |(path, _)| path.as_str())
                .is_ok()
        }) {
            return false;
        }
        self.files.contains(path) || !excluded(ctx, relative)
    }
}

/// Locate Codex endpoints without adding fallback names to standard host discovery.
fn collect_directories(ctx: &Context, start: &Path, directories: &mut BTreeMap<PathBuf, bool>) {
    let Some(inside_host) = initial_host_scope(&ctx.root, start) else {
        return;
    };
    let mut pending = vec![(start.to_owned(), inside_host)];
    while let Some((directory, inside_host)) = pending.pop() {
        if !ctx.root.starts_with(&directory)
            && report_path(&ctx.root, &directory)
                .is_some_and(|rel| excluded(ctx, &format!("{rel}/")))
        {
            continue;
        }
        match directories.entry(directory.clone()) {
            Entry::Vacant(entry) => {
                entry.insert(inside_host);
            },
            Entry::Occupied(mut entry) if inside_host && !*entry.get() => {
                entry.insert(true);
            },
            Entry::Occupied(_) => continue,
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let path = entry.path();
                if !pruned(&path, inside_host) && !has_git_marker(&path) {
                    let inside_host = (inside_host || is_host_dir(&path)) && path != ctx.root;
                    pending.push((path, inside_host));
                }
            }
        }
    }
}

/// Give an explicitly walked checkout its own pruning boundary.
fn initial_host_scope(root: &Path, start: &Path) -> Option<bool> {
    let mut ancestors = Vec::new();
    for directory in start.ancestors() {
        if directory == root || has_git_marker(directory) {
            return ancestors
                .into_iter()
                .rev()
                .try_fold(false, |inside_host, path| {
                    (!pruned(path, inside_host)).then(|| inside_host || is_host_dir(path))
                });
        }
        ancestors.push(directory);
    }
    Some(walk::markerless_host_root(start).is_some())
}

/// Mirror the host-layout exemption when finding extra endpoints.
pub(crate) fn is_host_dir(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|name| name.to_str()),
        Some(".claude" | ".cursor" | ".agents" | ".opencode")
    )
}

/// Skip the same generated and dependency directories as ordinary discovery.
fn pruned(path: &Path, inside_host: bool) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name == Some(".git")
        || (!inside_host
            && matches!(
                name,
                Some("node_modules" | "target" | "vendor" | ".venv" | "dist")
            ))
}

/// Recognize ordinary repositories and linked worktrees.
pub(crate) fn has_git_marker(path: &Path) -> bool {
    fs::metadata(path.join(".git")).is_ok_and(|marker| marker.is_file() || marker.is_dir())
}

/// Unreportable paths still need a name in chain-level diagnostics.
pub(crate) fn display_path(root: &Path, path: &Path) -> String {
    walk::relative_path(root, path)
        .as_deref()
        .map_or_else(|_| path.to_string_lossy().into_owned(), walk::slash_path)
}

/// Resolve the installed path without relying on the process working directory.
pub(crate) fn report_path(root: &Path, path: &Path) -> Option<String> {
    let relative = walk::relative_path(root, path).ok()?;
    relative.to_str()?;
    Some(walk::slash_path(&relative))
}

/// Keep fallback recognition and candidate probing on the same name rules.
pub(crate) fn valid_fallbacks(names: &[String]) -> impl Iterator<Item = &str> {
    names
        .iter()
        .map(|name| name.trim())
        .filter(|name| valid_fallback(name))
}

/// Use the same name restrictions as the loader on this executor's platform.
fn valid_fallback(name: &str) -> bool {
    !(matches!(name, "" | "." | "..")
        || name.contains(['/', '\0'])
        || cfg!(windows) && name.contains(['\\', ':']))
}
