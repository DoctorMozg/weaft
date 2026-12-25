//! ADR-0007: `duplicate_skill` + `missing_skill_md` on-disk layout passes.
//!
//! These tests build a `skills/` tree in a temp dir, wrap it in a minimal `Project` whose `root`
//! points at it, and exercise the layout pass and aggregate strict mode. The contract (ADR §6, §7):
//! - both `skills/dup.md` and `skills/dup/SKILL.md` present → one `duplicate_skill` diagnostic,
//!   a warning when `!strict` and an error when `strict`;
//! - a `skills/x/` with `.md` files but no `SKILL.md` → one `missing_skill_md` warning that stays
//!   a warning even under `--strict`;
//! - a well-formed `skills/x/SKILL.md` → zero layout diagnostics;
//! - an empty `skills/` or no `skills/` at all → zero diagnostics, no panic.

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
    use crate::test_support::collection_project;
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
