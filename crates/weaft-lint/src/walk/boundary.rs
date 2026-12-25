//! Checkout boundaries and host directories: which installed layout a path is read against.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::root::{has_git_marker, relative_suffix};
use crate::discovery::TABLE;
use crate::error::ToolError;

pub(super) const HOST_DIRS: &[&str] = &[".claude", ".cursor", ".opencode", ".agents"];
pub(super) const EXCLUDED_DIRS: &[&str] = &["node_modules", "target", "vendor", ".venv", "dist"];

/// Where a walk interprets installed paths and whether its start is inside a host layout.
pub(super) struct WalkScope<'a> {
    pub(super) boundary: Option<&'a Path>,
    pub(super) inside_host: bool,
}

/// Stop at the invocation root or the closest nested or external checkout.
pub(super) fn checkout_boundary<'a>(
    root: &Path,
    start: &'a Path,
) -> Result<Option<&'a Path>, ToolError> {
    for directory in start.ancestors() {
        if relative_suffix(directory, root).is_some_and(|suffix| suffix.as_os_str().is_empty())
            || has_git_marker(directory)?
        {
            return Ok(Some(directory));
        }
    }
    Ok(None)
}

/// Recognize an external markerless host tree only when its path names a discovery layout.
pub(crate) fn markerless_host_root(start: &Path) -> Option<&Path> {
    if start.file_name().is_some_and(is_host_dir) {
        return start.parent();
    }
    for (child, parent) in start.ancestors().zip(start.ancestors().skip(1)) {
        let host_dir = parent.file_name().filter(|name| is_host_dir(name));
        let layout_dir = child.file_name().and_then(OsStr::to_str);
        let (Some(host_dir), Some(layout_dir)) = (host_dir.and_then(OsStr::to_str), layout_dir)
        else {
            continue;
        };
        if TABLE.iter().any(|entry| {
            let mut parts = entry.pattern.split('/');
            parts.next() == Some(host_dir)
                && parts.next() == Some(layout_dir)
                && parts.next().is_some()
        }) {
            return parent.parent();
        }
    }
    None
}

/// Preserve checkout boundaries for pruning and classification, independent of report paths.
pub(super) fn start_scope<'a>(
    root: &Path,
    start: &'a Path,
) -> Result<Option<WalkScope<'a>>, ToolError> {
    let Some(boundary) = checkout_boundary(root, start)? else {
        return Ok(Some(WalkScope {
            boundary: None,
            inside_host: markerless_host_root(start).is_some(),
        }));
    };
    let ancestors: Vec<_> = start
        .ancestors()
        .take_while(|path| *path != boundary)
        .collect();
    let mut inside_host = false;
    for directory in ancestors.into_iter().rev() {
        let Some(scope) = descend_scope(directory, inside_host)? else {
            return Ok(None);
        };
        inside_host = scope;
    }
    Ok(Some(WalkScope {
        boundary: Some(boundary),
        inside_host,
    }))
}

/// A host directory exempts its descendants from ordinary skip names.
pub(super) fn descend_scope(path: &Path, inside_host: bool) -> Result<Option<bool>, ToolError> {
    let name = path.file_name().unwrap_or_default();
    if name == ".git"
        || (!inside_host
            && name
                .to_str()
                .is_some_and(|name| EXCLUDED_DIRS.contains(&name)))
        || has_git_marker(path)?
    {
        return Ok(None);
    }
    Ok(Some(inside_host || is_host_dir(name)))
}

fn is_host_dir(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| HOST_DIRS.contains(&name))
}

/// Dangling links and directory links are not regular installed files.
pub(super) fn link_to_regular_file(path: &Path) -> io::Result<bool> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// A linked manifest or skill marker must belong to its installed checkout.
pub(super) fn native_evidence_path(checkout: &Path, path: &Path) -> Option<PathBuf> {
    let (resolved, same_checkout) = native_evidence_target(checkout, path)?;
    same_checkout.then_some(resolved)
}

pub(super) fn native_evidence_target(checkout: &Path, path: &Path) -> Option<(PathBuf, bool)> {
    let checkout = checkout.canonicalize().ok()?;
    let resolved = path.canonicalize().ok()?;
    let parent = resolved.parent()?;
    let same_checkout = relative_suffix(parent, &checkout).is_some()
        && checkout_boundary(&checkout, parent).ok()? == Some(checkout.as_path());
    link_to_regular_file(&resolved)
        .ok()?
        .then_some((resolved, same_checkout))
}

/// Verify a new layout source without accepting a target outside its scan root.
pub(crate) fn contained_regular_file(root: &Path, path: &Path) -> io::Result<bool> {
    let resolved = path.canonicalize()?;
    if !resolved.starts_with(root.canonicalize()?) {
        return Ok(false);
    }
    Ok(fs::metadata(resolved)?.is_file())
}

/// Evidence with unreadable contents still identifies its installed host by path.
pub(crate) fn read_evidence(root: &Path, path: &Path) -> Option<io::Result<String>> {
    match contained_regular_file(root, path) {
        Ok(true) => Some(fs::read_to_string(path)),
        Ok(false) | Err(_) => None,
    }
}

pub(crate) fn skipped_read_reason(error: &io::Error) -> &'static str {
    if error.kind() == ErrorKind::InvalidData {
        "file contents are not valid UTF-8"
    } else {
        "file could not be read"
    }
}
