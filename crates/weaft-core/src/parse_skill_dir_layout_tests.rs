//! ADR-0007: two-mode Skill source collection (flat `skills/<name>.md` PLUS directory
//! `skills/<name>/SKILL.md`).
//!
//! These tests drive `load_skill_dir(skills_dir)` — the Skill-only collector — directly against an on-disk `skills/` tree built in a temp dir. The
//! contract (ADR §1, §6, §8, §13):
//! - a `skills/<name>/SKILL.md` becomes one Skill-kind artifact whose `source_path` ends in
//!   `SKILL.md`;
//! - a flat `skills/<name>.md` still loads (regression);
//! - when both forms resolve to the same stem the directory form wins and the flat file is
//!   silently excluded (one artifact; the `duplicate_skill` lint surfaces the coexistence);
//! - descent is exactly one level — `skills/<name>/phases/*.md` are never collected;
//! - flat and directory skills with distinct stems coexist;
//! - a `kind:` frontmatter override still reclassifies a directory skill (shared `parse_artifact`).
//!
//! The temp-dir scaffolding follows the existing `v2_folder_kind_tests` convention (`std::env::temp_dir()` +
//! `process::id()` + a per-test sub-tag, since this binary's tests share one PID).

use super::*;
use crate::ir::Artifact;
use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

/// A fresh, empty `skills/` directory unique to `(tag, pid)`. The whole project dir is removed
/// first so a re-run after a crash starts clean; the caller writes the skill sources into the
/// returned `skills/` path. Returns the `skills/` dir itself (the `load_skill_dir` argument).
fn fresh_skills_dir(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("weaft-skilldir-{}-{}", tag, std::process::id()));
    drop(fs::remove_dir_all(&root));
    let skills = root.join("skills");
    fs::create_dir_all(&skills).expect("create temp skills dir");
    skills
}

/// Write `relative` under `skills_dir`, creating parent folders as needed.
fn write_under(skills_dir: &Path, relative: &str, contents: &str) {
    let path = skills_dir.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create skill subfolder");
    }
    fs::write(&path, contents).expect("write skill source file");
}

/// Remove the whole temp project root (the parent of `skills_dir`).
fn cleanup(skills_dir: &Path) {
    if let Some(root) = skills_dir.parent() {
        drop(fs::remove_dir_all(root));
    }
}

/// The single artifact named `name`, panicking if absent — keeps assertions terse.
fn artifact_named<'a>(artifacts: &'a [Artifact], name: &str) -> &'a Artifact {
    artifacts
        .iter()
        .find(|a| a.frontmatter.name == name)
        .unwrap_or_else(|| panic!("no artifact named {name:?} in collected skills"))
}

#[test]
fn directory_skill_loads_from_skill_md() {
    // ADR §1: a `skills/<name>/SKILL.md` must collect as exactly one Skill-kind artifact whose
    // `source_path` ends in `SKILL.md` and whose name comes from the SKILL.md frontmatter.
    let skills = fresh_skills_dir("dir-loads");
    write_under(
        &skills,
        "greeter/SKILL.md",
        "---\nname: greeter\ndescription: Says hello.\n---\nHello there.\n",
    );

    let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
        .map(|(skills, _)| skills)
        .expect("a directory skill must load");
    assert_eq!(
        artifacts.len(),
        1,
        "exactly one artifact for one directory skill; got: {artifacts:?}",
    );
    let greeter = artifact_named(&artifacts, "greeter");
    assert_eq!(
        greeter.kind,
        ArtifactKind::Skill,
        "a directory skill must be Skill-kind",
    );
    assert_eq!(
        greeter.source_path.file_name(),
        Some(OsStr::new("SKILL.md")),
        "a directory skill's source_path must point at its SKILL.md",
    );

    cleanup(&skills);
}

#[test]
fn flat_skill_still_loads() {
    // Regression (ADR §1): the existing flat form `skills/<name>.md` must still collect as a
    // Skill-kind artifact under the new two-mode collector.
    let skills = fresh_skills_dir("flat-loads");
    write_under(
        &skills,
        "safe.md",
        "---\nname: safe\ndescription: A flat skill.\n---\nBe careful.\n",
    );

    let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
        .map(|(skills, _)| skills)
        .expect("a flat skill must still load");
    assert_eq!(
        artifacts.len(),
        1,
        "exactly one artifact for one flat skill; got: {artifacts:?}",
    );
    let safe = artifact_named(&artifacts, "safe");
    assert_eq!(
        safe.kind,
        ArtifactKind::Skill,
        "a flat skill must be Skill-kind",
    );

    cleanup(&skills);
}

#[test]
fn directory_form_shadows_flat_form() {
    // ADR §6: when both `skills/dup.md` and `skills/dup/SKILL.md` exist, the directory form
    // wins — exactly one `dup` artifact, and its source_path is the SKILL.md (the flat file is
    // silently excluded here; the `duplicate_skill` lint surfaces the coexistence separately).
    let skills = fresh_skills_dir("shadow");
    write_under(
        &skills,
        "dup.md",
        "---\nname: dup\ndescription: the FLAT form.\n---\nFlat body.\n",
    );
    write_under(
        &skills,
        "dup/SKILL.md",
        "---\nname: dup\ndescription: the DIRECTORY form.\n---\nDirectory body.\n",
    );

    let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
        .map(|(skills, _)| skills)
        .expect("coexisting forms must load");
    let dups: Vec<&Artifact> = artifacts
        .iter()
        .filter(|a| a.frontmatter.name == "dup")
        .collect();
    assert_eq!(
        dups.len(),
        1,
        "the directory form must shadow the flat form — exactly one `dup` artifact; got: {artifacts:?}",
    );
    assert_eq!(
        dups[0].source_path.file_name(),
        Some(OsStr::new("SKILL.md")),
        "the surviving `dup` artifact must be the directory form (source_path = SKILL.md)",
    );

    cleanup(&skills);
}

#[test]
fn non_skill_md_files_in_skill_dir_are_not_artifacts() {
    // ADR §8: descent is one level only. A `skills/greeter/phases/research.md` (and any other
    // non-SKILL.md file inside the skill dir) must NOT be collected as an artifact — only the
    // skill's own SKILL.md is.
    let skills = fresh_skills_dir("one-level");
    write_under(
        &skills,
        "greeter/SKILL.md",
        "---\nname: greeter\ndescription: Says hello.\n---\n{% include \"phases/research.md\" %}\n",
    );
    write_under(
        &skills,
        "greeter/phases/research.md",
        "Phase research content.\n",
    );

    let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
        .map(|(skills, _)| skills)
        .expect("a directory skill with phases must load");
    assert_eq!(
        artifacts.len(),
        1,
        "only the SKILL.md is an artifact; the phase file must not be collected; got: {artifacts:?}",
    );

    cleanup(&skills);
}

#[test]
fn mixed_flat_and_directory_skills_coexist() {
    // A project may freely mix forms (ADR §2): a flat `skills/flat.md` and a directory
    // `skills/dir/SKILL.md` with distinct stems must both load — two artifacts.
    let skills = fresh_skills_dir("mixed");
    write_under(
        &skills,
        "flat.md",
        "---\nname: flat\ndescription: a flat skill.\n---\nFlat body.\n",
    );
    write_under(
        &skills,
        "dir/SKILL.md",
        "---\nname: dir\ndescription: a directory skill.\n---\nDir body.\n",
    );

    let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
        .map(|(skills, _)| skills)
        .expect("mixed forms must load");
    assert_eq!(
        artifacts.len(),
        2,
        "a flat and a directory skill with distinct stems must both load; got: {artifacts:?}",
    );
    // Both forms must be present and Skill-kind.
    assert_eq!(artifact_named(&artifacts, "flat").kind, ArtifactKind::Skill);
    assert_eq!(artifact_named(&artifacts, "dir").kind, ArtifactKind::Skill);

    cleanup(&skills);
}

#[test]
fn kind_override_still_applies_to_directory_skill() {
    // ADR §1: the directory form is parsed through the same `parse_artifact` path, so a `kind:`
    // frontmatter override must still reclassify it. A `skills/rev/SKILL.md` declaring
    // `kind: subagent` must end up Subagent-kind.
    let skills = fresh_skills_dir("dir-kind-override");
    write_under(
        &skills,
        "rev/SKILL.md",
        "---\nname: rev\ndescription: lives in skills/ but is a subagent.\nkind: subagent\n---\nReview code.\n",
    );

    let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
        .map(|(skills, _)| skills)
        .expect("a directory skill with kind override must load");
    let rev = artifact_named(&artifacts, "rev");
    assert_eq!(
        rev.kind,
        ArtifactKind::Subagent,
        "a `kind: subagent` override on a directory SKILL.md must reclassify it to Subagent",
    );

    cleanup(&skills);
}

#[test]
fn stray_top_level_skill_md_is_excluded_from_flat_set() {
    // A `SKILL.md` placed directly under `skills/` (not inside a `skills/<name>/` subdir) is
    // neither a valid flat skill nor a valid directory skill: there is no parent subdir named
    // like a skill, and the flat collector filters out paths whose file_name == "SKILL.md".
    // So it produces zero artifacts.
    let skills = fresh_skills_dir("stray-skill-md");
    write_under(
        &skills,
        "SKILL.md",
        "---\nname: stray\ndescription: a top-level SKILL.md, not a directory skill.\n---\nBody.\n",
    );

    let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
        .map(|(skills, _)| skills)
        .expect("a stray top-level SKILL.md must load cleanly");
    assert_eq!(
        artifacts.len(),
        0,
        "a stray skills/SKILL.md is neither a flat nor a directory skill — zero artifacts; got: {artifacts:?}",
    );

    cleanup(&skills);
}

#[test]
fn dot_named_skill_directory_does_not_crash() {
    // Regression: a skills/ subdirectory whose name ends in `.md` (e.g. `skills/v0.1/`,
    // `skills/foo.md/`) is a valid directory-skill layout. Before the file-type guard was
    // added to `markdown_paths`, the flat collector would try to `read` the directory and
    // crash with "Is a directory" (os error 21). With the fix it is filtered out from the
    // flat branch and collected correctly as a directory skill instead.
    let skills = fresh_skills_dir("dot-named-dir");
    let subdir = skills.join("foo.md");
    fs::create_dir_all(&subdir).unwrap();
    fs::write(
        subdir.join("SKILL.md"),
        "---\nname: foo-dotmd\ndescription: directory skill with a dot in the folder name.\n---\nBody.\n",
    )
    .unwrap();

    let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
        .map(|(skills, _)| skills)
        .expect("a skills/foo.md/SKILL.md directory skill must load without crashing");
    assert_eq!(
        artifacts.len(),
        1,
        "expected exactly one artifact; got: {artifacts:?}"
    );
    assert_eq!(
        artifacts[0]
            .source_path
            .file_name()
            .and_then(|n| n.to_str()),
        Some("SKILL.md"),
        "source_path must be the SKILL.md file, not the directory",
    );

    cleanup(&skills);
}
