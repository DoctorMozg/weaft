//! Skill-layout lint passes (ADR-0007): on-disk checks over the `skills/` directory.
//!
//! Two passes re-derive the raw on-disk facts from `project.root.join("skills")` (not from
//! `project.artifacts`, which the parser has already de-duplicated):
//! - `duplicate_skill` (ADR §6): both `skills/<name>.md` and `skills/<name>/SKILL.md` exist —
//!   the directory form wins, the flat file is shadowed. Warn-by-default, hard error under
//!   `--strict`.
//! - `missing_skill_md` (ADR §7): a `skills/<name>/` directory holds `.md` files but no
//!   `SKILL.md` — its content is ignored. Always a warning (never escalated under `--strict`).

use crate::diag::Diagnostic;
use crate::ir::{Project, Unit};
use std::collections::BTreeMap;
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

pub fn check(project: &Project) -> Vec<Diagnostic> {
    let flat = !project.is_collection();
    super::per_unit(project, |unit| check_unit(unit, flat))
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

/// ADR-0007: `duplicate_skill` + `missing_skill_md` on-disk layout passes.
///
/// These tests build a `skills/` tree in a temp dir, wrap it in a minimal `Project` whose `root`
/// points at it, and exercise the layout pass and aggregate strict mode. The contract (ADR §6, §7):
/// - both `skills/dup.md` and `skills/dup/SKILL.md` present → one `duplicate_skill` diagnostic,
///   a warning when `!strict` and an error when `strict`;
/// - a `skills/x/` with `.md` files but no `SKILL.md` → one `missing_skill_md` warning that stays
///   a warning even under `--strict`;
/// - a well-formed `skills/x/SKILL.md` → zero layout diagnostics;
/// - an empty `skills/` or no `skills/` at all → zero diagnostics, no panic.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::Severity;
    use crate::ir::{Meta, ProjectInfo, Targets};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// A fresh, empty temp project root unique to `(tag, pid)`, removed first so a crashed re-run
    /// starts clean. The caller writes a `skills/` tree beneath it; some tests deliberately do NOT
    /// create `skills/` (the missing-dir case).
    fn fresh_root(tag: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("weaft-layoutlint-{}-{}", tag, std::process::id()));
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(&root).expect("create temp project root");
        root
    }

    /// Write `relative` under `root`, creating parent folders as needed.
    fn write_under(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create folder");
        }
        fs::write(&path, contents).expect("write file");
    }

    /// A minimal `Project` rooted at `root` with no in-memory artifacts — the layout passes read
    /// the filesystem under `root.join("skills")`, not `project.artifacts`.
    fn project_at(root: PathBuf) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0.1.0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: Targets::default(),
                parameters: BTreeMap::new(),
                model_profiles: BTreeMap::new(),
                template_imports: Vec::new(),
                shared_resources: Vec::new(),
                settings: None,
                mcp_servers: BTreeMap::new(),
                ignore: Vec::new(),
                plugin: None,
                lint: None,
                plugins_dir: None,
                marketplace: None,
            },
            artifacts: Vec::new(),
            root,
            collection: None,
            warnings: Vec::new(),
        }
    }

    /// The diagnostics carrying `rule`.
    fn with_rule<'a>(diags: &'a [Diagnostic], rule: &rules::Rule) -> Vec<&'a Diagnostic> {
        diags.iter().filter(|d| d.rule() == rule).collect()
    }

    #[test]
    fn duplicate_skill_warns_without_strict() {
        // ADR §6: both forms present, `strict=false` → exactly one duplicate_skill WARNING.
        let root = fresh_root("dup-warn");
        write_under(
            &root,
            "skills/dup.md",
            "---\nname: dup\ndescription: flat.\n---\nflat.\n",
        );
        write_under(
            &root,
            "skills/dup/SKILL.md",
            "---\nname: dup\ndescription: dir.\n---\ndir.\n",
        );
        let project = project_at(root.clone());

        let diags = check(&project);
        let dup = with_rule(&diags, &rules::WLX002);
        assert_eq!(
            dup.len(),
            1,
            "exactly one duplicate_skill diagnostic for a coexistence; got: {diags:?}",
        );
        assert_eq!(
            dup[0].severity,
            Severity::Warning,
            "duplicate_skill without --strict must be a warning",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn duplicate_skill_errors_with_strict() {
        // ADR §6: the same coexistence under `strict=true` → an error-severity duplicate_skill.
        let root = fresh_root("dup-error");
        write_under(
            &root,
            "skills/dup.md",
            "---\nname: dup\ndescription: flat.\n---\nflat.\n",
        );
        write_under(
            &root,
            "skills/dup/SKILL.md",
            "---\nname: dup\ndescription: dir.\n---\ndir.\n",
        );
        let project = project_at(root.clone());

        let diags = crate::lint::run(&project, true, &|_| true);
        let dup = with_rule(&diags, &rules::WLX002);
        assert_eq!(
            dup.len(),
            1,
            "exactly one duplicate_skill diagnostic under --strict; got: {diags:?}",
        );
        assert!(
            dup[0].is_error(),
            "duplicate_skill under --strict must be a hard error",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn missing_skill_md_warns() {
        // ADR §7: a `skills/x/` with `.md` files but no SKILL.md → one missing_skill_md warning.
        let root = fresh_root("missing-warn");
        write_under(&root, "skills/x/notes.md", "loose notes, not a SKILL.md\n");
        let project = project_at(root.clone());

        let diags = check(&project);
        let missing = with_rule(&diags, &rules::WLS003);
        assert_eq!(
            missing.len(),
            1,
            "exactly one missing_skill_md diagnostic for a dir with .md but no SKILL.md; got: {diags:?}",
        );
        assert_eq!(
            missing[0].severity,
            Severity::Warning,
            "missing_skill_md must be a warning",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn missing_skill_md_stays_warning_under_strict() {
        // ADR §7: missing_skill_md is an authoring foot-gun, NOT a coexistence conflict, so it is
        // never escalated — it stays a warning even under `--strict`.
        let root = fresh_root("missing-strict");
        write_under(&root, "skills/x/notes.md", "loose notes, not a SKILL.md\n");
        let project = project_at(root.clone());

        let diags = crate::lint::run(&project, true, &|_| true);
        let missing = with_rule(&diags, &rules::WLS003);
        assert_eq!(
            missing.len(),
            1,
            "exactly one missing_skill_md diagnostic under --strict; got: {diags:?}",
        );
        assert_eq!(
            missing[0].severity,
            Severity::Warning,
            "missing_skill_md must remain a warning under --strict (never escalated)",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn directory_with_skill_md_produces_no_layout_diagnostic() {
        // ADR §7: a well-formed `skills/x/SKILL.md` raises neither layout diagnostic.
        let root = fresh_root("well-formed");
        write_under(
            &root,
            "skills/x/SKILL.md",
            "---\nname: x\ndescription: well-formed.\n---\nbody.\n",
        );
        let project = project_at(root.clone());

        let diags = check(&project);
        assert!(
            diags.is_empty(),
            "a well-formed directory skill must produce no layout diagnostics; got: {diags:?}",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn empty_skills_dir_is_silent() {
        // An empty `skills/` directory → zero layout diagnostics, no panic.
        let root = fresh_root("empty-skills");
        fs::create_dir_all(root.join("skills")).expect("create empty skills dir");
        let project = project_at(root.clone());

        let diags = check(&project);
        assert!(
            diags.is_empty(),
            "an empty skills/ dir must produce no layout diagnostics; got: {diags:?}",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn missing_skills_dir_is_silent() {
        // No `skills/` directory at all → zero diagnostics, no panic (absence of skills is legal).
        let root = fresh_root("no-skills");
        let project = project_at(root.clone());

        let diags = check(&project);
        assert!(
            diags.is_empty(),
            "a project with no skills/ dir must produce no layout diagnostics; got: {diags:?}",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn layout_scans_plugin_skills_dir() {
        use crate::plugin::test_support::collection_project;
        let root = std::env::temp_dir().join(format!("weaft-layout-plugin-{}", std::process::id()));
        drop(fs::remove_dir_all(&root));
        let skills = root.join("plugins/alpha/skills");
        write_under(&skills, "dup.md", "---\nname: dup\ndescription: d\n---\n");
        write_under(
            &skills,
            "dup/SKILL.md",
            "---\nname: dup\ndescription: d\n---\n",
        );
        write_under(&skills, "x/notes.md", "notes\n");
        let project = collection_project(&root, &[("alpha", vec![])]);

        let found = check(&project);
        assert!(
            found.iter().all(|d| d.rule() != &rules::WLX002),
            "collection pairs belong to weaft::plugin::duplicate: {found:?}"
        );
        let missing: Vec<_> = found
            .iter()
            .filter(|d| d.rule() == &rules::WLS003)
            .collect();
        assert_eq!(missing.len(), 1, "{found:?}");
        assert_eq!(missing[0].plugin.as_deref(), Some("alpha"));
        drop(fs::remove_dir_all(&root));
    }
}
