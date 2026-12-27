//! Reading artifact files from disk.

use super::artifact::parse_artifact;
use crate::diag::WeftError;
use crate::fs::{entries, read};
use crate::ir::Artifact;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;

pub(crate) type ArtifactObserver<'a> = dyn FnMut(&Artifact, &str) + 'a;

#[derive(Clone, Copy)]
pub(crate) struct ArtifactSource<'a> {
    pub(crate) root: &'a Path,
    pub(crate) containment: Option<(&'a str, &'a Path)>,
    pub(crate) literal_markdown: &'a [String],
}

impl<'a> ArtifactSource<'a> {
    pub(crate) fn project(root: &'a Path) -> Self {
        Self {
            root,
            containment: None,
            literal_markdown: &[],
        }
    }
}

pub(super) fn read_artifact(
    path: &Path,
    kind: ArtifactKind,
    input: ArtifactSource<'_>,
    observe: &mut ArtifactObserver<'_>,
) -> Result<Artifact, WeftError> {
    let source = if let Some((plugin, canonical_root)) = input.containment {
        let contained = crate::fs::check_contained_path(plugin, input.root, path, canonical_root)?;
        read(&contained)?
    } else {
        read(path)?
    };
    let literal = crate::ir::marks_literal_markdown(input.root, input.literal_markdown, path);
    let artifact = parse_artifact(path, &source, kind, literal)?;
    observe(&artifact, &source);
    Ok(artifact)
}

/// Collect every `*.md` path directly inside `dir`. Order is irrelevant here — the caller
/// sorts the merged artifact list deterministically — but errors on an unreadable directory.
pub(super) fn markdown_paths(dir: &Path) -> Result<Vec<PathBuf>, WeftError> {
    Ok(entries(dir)?
        .into_iter()
        .filter(|(_, kind)| kind.is_file())
        .map(|(path, _)| path)
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("md"))
        .collect())
}
