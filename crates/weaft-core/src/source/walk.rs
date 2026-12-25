//! Walking the kind folders under a source root.

use super::read::{ArtifactObserver, markdown_paths, read_artifact};
use super::skills::load_skill_dir;
use crate::diag::WeftError;
use crate::hooks::HookAdvisory;
use crate::ir::Artifact;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;

/// A root's file-backed artifacts, the flat skills shadowed by directory skills, and the
/// advisories raised while reading `hooks/`.
pub(crate) struct LoadedArtifacts {
    pub(crate) artifacts: Vec<Artifact>,
    pub(crate) shadowed: Vec<PathBuf>,
    pub(crate) hook_advisories: Vec<HookAdvisory>,
}

/// Load every kind-folder under `root` into a single deterministically-ordered artifact list.
/// The containing folder sets each artifact's kind via [`ArtifactKind::from_folder`];
/// a `kind:` frontmatter override then wins over the folder. Unknown top-level folders are not
/// folder-backed kinds, so they are simply skipped — never an error (C-SOURCE-LAYOUT).
pub(crate) fn load_artifacts_with_shadowed(
    root: &Path,
    containment: Option<(&str, &Path)>,
    observe: &mut ArtifactObserver<'_>,
) -> Result<LoadedArtifacts, WeftError> {
    let mut artifacts: Vec<Artifact> = Vec::new();
    let mut shadowed: Vec<PathBuf> = Vec::new();
    let mut hook_advisories = Vec::new();
    for kind in ArtifactKind::all() {
        // Only the prose kinds are folder-backed; `as_str` is exactly the folder name for
        // those and round-trips through `from_folder` (the manifest-only kinds return None).
        let folder = kind.as_str();
        if ArtifactKind::from_folder(folder) != Some(*kind) {
            continue;
        }
        // Skill is the only two-mode kind (flat `skills/<name>.md` PLUS directory
        // `skills/<name>/SKILL.md`, ADR-0007); every other folder-backed kind stays flat-only.
        if *kind == ArtifactKind::Skill {
            let (skills, hidden) = load_skill_dir(root, &root.join(folder), containment, observe)?;
            artifacts.extend(skills);
            shadowed.extend(hidden);
        } else if *kind == ArtifactKind::Hook {
            // ADR-0027: hooks are one structured hooks/hooks.json, never Markdown.
            let (hook, advisories) = crate::hooks::load_hooks_dir(root, containment)?;
            artifacts.extend(hook);
            hook_advisories = advisories;
        } else {
            artifacts.extend(load_kind_dir(
                root,
                &root.join(folder),
                *kind,
                containment,
                observe,
            )?);
        }
    }

    // Determinism (C-DETERMINISM): sort by (kind index, source path) so iteration order is
    // independent of the platform's read_dir ordering.
    artifacts.sort_by(|a, b| {
        a.kind
            .index()
            .cmp(&b.kind.index())
            .then_with(|| a.source_path.cmp(&b.source_path))
    });
    shadowed.sort();
    Ok(LoadedArtifacts {
        artifacts,
        shadowed,
        hook_advisories,
    })
}

/// Load every `*.md` file in one kind-folder into [`Artifact`]s tagged with `folder_kind`,
/// honoring a per-file `kind:` override. A missing folder yields an empty list — a project
/// need not populate every kind.
fn load_kind_dir(
    plugin_root: &Path,
    dir: &Path,
    folder_kind: ArtifactKind,
    containment: Option<(&str, &Path)>,
    observe: &mut ArtifactObserver<'_>,
) -> Result<Vec<Artifact>, WeftError> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let paths = markdown_paths(dir)?;
    paths
        .into_iter()
        .map(|path| read_artifact(&path, folder_kind, (plugin_root, containment), observe))
        .collect()
}
