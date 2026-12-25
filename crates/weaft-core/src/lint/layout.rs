//! Skill-layout lint passes (ADR-0007): on-disk checks over the `skills/` directory.
//!
//! Two passes re-derive the raw on-disk facts from `project.root.join("skills")` (not from
//! `project.artifacts`, which the parser has already de-duplicated):
//! - `duplicate_skill` (ADR §6): both `skills/<name>.md` and `skills/<name>/SKILL.md` exist —
//!   the directory form wins, the flat file is shadowed. Warn-by-default, hard error under
//!   `--strict`.
//! - `missing_skill_md` (ADR §7): a `skills/<name>/` directory holds `.md` files but no
//!   `SKILL.md` — its content is ignored. Always a warning (never escalated under `--strict`).

use super::hosts::per_unit;
use crate::diag::Diagnostic;
use crate::ir::{Project, Unit};
use std::collections::BTreeMap;
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

pub fn check(project: &Project) -> Vec<Diagnostic> {
    let flat = !project.is_collection();
    per_unit(project, |unit| check_unit(unit, flat))
}

/// Scan one unit's `skills/` directory. `duplicate_skill` is a flat-project warning; in a
/// collection the same pair is a `weaft::plugin::duplicate` error, so it has one owner.
fn check_unit(unit: Unit<'_>, flat: bool) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let skills_dir = unit.source_dir().join("skills");
    if !skills_dir.is_dir() {
        return out;
    }

    // Re-derive the raw on-disk facts: the parser has already dropped shadowed flat files
    // from `project.artifacts`, so coexistence is only visible by reading `skills/` directly.
    let (flat_stems, subdirs) = read_skills_dir(&skills_dir);

    // duplicate_skill (ADR §6): both `skills/<name>.md` and `skills/<name>/SKILL.md` exist. The
    // directory form wins at parse time; surface the ambiguity here. Warn-by-default, hard error
    // under `--strict`.
    for (stem, flat_path) in flat_stems.iter().filter(|_| flat) {
        if subdirs.contains_key(stem.as_str()) {
            let message = format!(
                "skill `{stem}` exists as both `{flat_path}` and `{stem}/SKILL.md`; \
                 the directory form wins"
            );
            out.push(
                Diagnostic::warning(&rules::WLX002, message)
                    .with_artifact(ArtifactKind::Skill, stem)
                    .with_help("remove one of the two forms to avoid ambiguity"),
            );
        }
    }

    // missing_skill_md (ADR §7): a `skills/<name>/` subdir holding `.md` files but no `SKILL.md`
    // is silently ignored by the parser. Always a warning (never escalated under `--strict`); a
    // pure-asset subdir with no `.md` files at all stays silent.
    for (dir_name, has_skill_md) in &subdirs {
        if !has_skill_md && has_md_files(&skills_dir.join(dir_name)) {
            out.push(
                Diagnostic::warning(
                    &rules::WLS003,
                    format!("directory `skills/{dir_name}/` has no SKILL.md; ignored"),
                )
                .with_artifact(ArtifactKind::Skill, dir_name)
                .with_help(
                    "rename the file to `SKILL.md` (uppercase) for it to be collected as a skill",
                ),
            );
        }
    }

    out
}

/// Read `skills_dir` once and split it into the two views the passes need:
/// - `flat_stems`: every `*.md` directly inside `skills_dir` (excluding a stray top-level
///   `SKILL.md`), mapping its file stem to a display path for the diagnostic message;
/// - `subdirs`: every immediate subdirectory name, mapping to whether it contains a `SKILL.md`.
///
/// `BTreeMap` keeps both views in sorted order so the emitted diagnostics are deterministic
/// (C-DETERMINISM). Unreadable entries are silently skipped — a lint must not abort on I/O noise.
fn read_skills_dir(skills_dir: &Path) -> (BTreeMap<String, String>, BTreeMap<String, bool>) {
    let mut flat_stems = BTreeMap::new();
    let mut subdirs = BTreeMap::new();

    let Ok(entries) = std::fs::read_dir(skills_dir) else {
        return (flat_stems, subdirs);
    };

    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            if let Some(dir_name) = path.file_name().and_then(|s| s.to_str()) {
                let has_skill_md = path.join("SKILL.md").is_file();
                subdirs.insert(dir_name.to_string(), has_skill_md);
            }
        } else if is_markdown(&path) && path.file_name() != Some(std::ffi::OsStr::new("SKILL.md")) {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                flat_stems.insert(stem.to_string(), path.display().to_string());
            }
        }
    }

    (flat_stems, subdirs)
}

/// Does `dir` contain at least one `*.md` file directly inside it? Returns `false` on an
/// unreadable directory — the pass treats I/O failure as "no markdown to warn about".
fn has_md_files(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .any(|e| is_markdown(&e.path()))
}

/// A `*.md` path (case-sensitive extension, matching the parser's `markdown_paths`).
fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()) == Some("md")
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
