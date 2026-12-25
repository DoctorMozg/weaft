//! Loading skills in both the flat and the directory form.

use super::read::{ArtifactObserver, markdown_paths, read_artifact};
use crate::diag::WeftError;
use crate::fs::subdirectories;
use crate::ir::Artifact;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;

/// Load Skill-kind artifacts from `skills_dir` in both supported forms (ADR-0007): the flat
/// `skills/<name>.md` file and the directory `skills/<name>/SKILL.md`. Descent is exactly one
/// level — files deeper than a skill's own `SKILL.md` (e.g. `phases/*.md`) are never collected.
/// When both forms resolve to the same stem the directory form wins and the flat file is silently
/// excluded here and returned as shadowed (the `duplicate_skill` lint surfaces the coexistence in
/// flat projects). A missing `skills/`
/// directory yields an empty list — a project need not have skills. Both forms go through the same
/// [`parse_artifact`](super::artifact::parse_artifact) path, so a `kind:` frontmatter override
/// still reclassifies either form.
pub(super) fn load_skill_dir(
    plugin_root: &Path,
    skills_dir: &Path,
    containment: Option<(&str, &Path)>,
    observe: &mut ArtifactObserver<'_>,
) -> Result<(Vec<Artifact>, Vec<PathBuf>), WeftError> {
    if !skills_dir.is_dir() {
        return Ok((Vec::new(), Vec::new()));
    }

    // Directory form: each immediate subdirectory's `SKILL.md`, iff it exists as a file. The
    // subdirectory name is the skill's stem; collect those stems so the flat branch can drop any
    // file the directory form shadows.
    let mut artifacts: Vec<Artifact> = Vec::new();
    let mut dir_stems: BTreeSet<String> = BTreeSet::new();
    let mut shadowed: Vec<PathBuf> = Vec::new();
    for subdir in subdirectories(skills_dir)? {
        let skill_md = subdir.join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        if let Some(stem) = subdir.file_name().and_then(|s| s.to_str()) {
            dir_stems.insert(stem.to_string());
        }
        artifacts.push(read_artifact(
            &skill_md,
            ArtifactKind::Skill,
            (plugin_root, containment),
            observe,
        )?);
    }

    // Flat form: every `*.md` directly inside `skills_dir`, minus a stray top-level `SKILL.md`
    // (not a directory skill) and minus any file whose stem the directory form already claims.
    for path in markdown_paths(skills_dir)? {
        if path.file_name() == Some(std::ffi::OsStr::new("SKILL.md")) {
            continue;
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if dir_stems.contains(stem) {
                shadowed.push(path);
                continue;
            }
        }
        artifacts.push(read_artifact(
            &path,
            ArtifactKind::Skill,
            (plugin_root, containment),
            observe,
        )?);
    }

    Ok((artifacts, shadowed))
}

#[cfg(test)]
#[path = "skills_tests.rs"]
mod tests;
