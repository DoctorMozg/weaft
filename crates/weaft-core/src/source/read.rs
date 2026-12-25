//! Reading artifact files from disk.

use super::artifact::parse_artifact;
use crate::diag::WeftError;
use crate::fs::read;
use crate::ir::Artifact;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;

pub(crate) type ArtifactObserver<'a> = dyn FnMut(&Artifact, &str) + 'a;

pub(super) fn read_artifact(
    path: &Path,
    kind: ArtifactKind,
    (plugin_root, containment): (&Path, Option<(&str, &Path)>),
    observe: &mut ArtifactObserver<'_>,
) -> Result<Artifact, WeftError> {
    let source = if let Some((plugin, canonical_root)) = containment {
        let contained = crate::fs::check_contained_path(plugin, plugin_root, path, canonical_root)?;
        read(&contained)?
    } else {
        read(path)?
    };
    let artifact = parse_artifact(path, &source, kind)?;
    observe(&artifact, &source);
    Ok(artifact)
}

/// Collect every `*.md` path directly inside `dir`. Order is irrelevant here — the caller
/// sorts the merged artifact list deterministically — but errors on an unreadable directory.
pub(super) fn markdown_paths(dir: &Path) -> Result<Vec<PathBuf>, WeftError> {
    Ok(std::fs::read_dir(dir)
        .map_err(|source| WeftError::Read {
            path: dir.to_path_buf(),
            source,
        })?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("md"))
        .collect())
}
