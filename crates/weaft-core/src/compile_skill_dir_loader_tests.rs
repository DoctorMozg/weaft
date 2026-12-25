//! ADR-0007: per-skill `loader_root` derivation + `fragments/` pre-registration.
//!
//! These tests cover the loader-root machinery:
//! - `skill_loader_root(source_path, project_root)` — the single, per-skill detection point:
//!   a `SKILL.md` source resolves to its own directory; anything else to `project_root` (ADR §2);
//! - directory-skill includes resolve relative to the skill dir (`{% include "phases/..." %}`),
//!   while `{% include "fragments/..." %}` resolves via the project-root named-template table for
//!   BOTH forms (ADR §4);
//! - a missing include is a hard render error (ADR §5, no silent fallback);
//! - a project with no `fragments/` dir still builds an environment (ADR §4).
//!
//! The render tests build an in-memory skill `Artifact` whose `source_path` points into a temp dir holding
//! the `phases/`/`fragments/` files, then call the public `render`.

use super::tests::fixture;
use super::*;
use crate::ir::Targets;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use weaft_hosts::capability::CLAUDE_CODE;

fn project() -> ProjectInfo {
    ProjectInfo {
        name: "proj".into(),
        version: "0.1.0".into(),
        description: String::new(),
        meta: Default::default(),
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
    }
}

/// A `Skill` named `name` with the given body and `source_path`. The `source_path` is what
/// `render` keys on to derive the per-skill loader root (`file_name` == "SKILL.md").
fn skill_at(name: &str, body: &str, source_path: PathBuf) -> Artifact {
    fixture(ArtifactKind::Skill, name, body, source_path)
}

/// A fresh, empty temp project root unique to `(tag, pid)`, removed first so a crashed re-run
/// starts clean. The caller writes `skills/`, `fragments/`, etc. beneath it.
fn fresh_root(tag: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("weaft-loaderroot-{}-{}", tag, std::process::id()));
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

#[test]
fn flat_skill_loader_root_is_project_root() {
    // ADR §2: a flat skill source (`skills/x.md`) must resolve its loader root to the project
    // root, leaving flat-skill include behavior unchanged.
    let root = skill_loader_root(Path::new("skills/x.md"), Path::new("/root"));
    assert_eq!(
        root,
        Path::new("/root"),
        "a flat skill's loader root must be the project root",
    );
}

#[test]
fn directory_skill_loader_root_is_skill_dir() {
    // ADR §2: a directory skill source (`skills/x/SKILL.md`) must resolve its loader root to
    // the skill's own directory (`skills/x`), so its relative includes resolve locally.
    let root = skill_loader_root(Path::new("skills/x/SKILL.md"), Path::new("/root"));
    assert_eq!(
        root,
        Path::new("skills/x"),
        "a directory skill's loader root must be its own SKILL.md parent directory",
    );
}

#[test]
fn fragment_include_resolves_for_directory_skill() {
    // ADR §4: a directory skill rooted at `skills/greeter/` must still resolve a
    // `{% include "fragments/note.md" %}` via the project-root named-template table — even
    // though `fragments/` is not under the skill's loader root.
    let root = fresh_root("dir-fragment");
    write_under(&root, "fragments/note.md", "FRAGMENT");
    write_under(
        &root,
        "skills/greeter/SKILL.md",
        "---\nname: greeter\ndescription: d.\n---\nbody",
    );

    let skill = skill_at(
        "greeter",
        "{% include \"fragments/note.md\" %}",
        root.join("skills/greeter/SKILL.md"),
    );
    let out = render(
        &skill,
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
    )
    .expect("a directory skill including a project-root fragment must render");
    assert!(
        out.contains("FRAGMENT"),
        "the project-root fragment must resolve for a directory skill; got: {out:?}",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn directory_skill_relative_include_resolves_from_skill_dir() {
    // ADR §2/§4: a directory skill's relative include (`{% include "phases/intro.md" %}`) must
    // resolve from its own directory (loader root = skill dir), rendering the phase content.
    let root = fresh_root("dir-relative");
    write_under(&root, "skills/greeter/phases/intro.md", "PHASE_CONTENT");
    write_under(
        &root,
        "skills/greeter/SKILL.md",
        "---\nname: greeter\ndescription: d.\n---\nbody",
    );

    let skill = skill_at(
        "greeter",
        "{% include \"phases/intro.md\" %}",
        root.join("skills/greeter/SKILL.md"),
    );
    let out = render(
        &skill,
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
    )
    .expect("a directory skill's relative phase include must render");
    assert!(
        out.contains("PHASE_CONTENT"),
        "the relative phase include must resolve from the skill dir; got: {out:?}",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn flat_skill_fragment_render_is_byte_identical() {
    // Regression anchor (ADR §4, §11): a flat skill whose body is exactly the fragment include
    // must render to the fragment content verbatim. The auto-prepended `ASK_IMPORT` is a
    // `{%- -%}`-trimmed import that renders to empty, so the output equals the fragment body
    // byte-for-byte. The fragment content is static (no `{{ host.* }}`) so the expected string
    // is unambiguous. This pins byte-identity of flat-skill output (the named-table is built from
    // the same project-root file the loader served).
    let root = fresh_root("flat-byte-identical");
    let fragment = "shared footer line\n";
    write_under(&root, "fragments/footer.md.j2", fragment);

    let skill = skill_at(
        "safe",
        "{% include \"fragments/footer.md.j2\" %}",
        root.join("skills/safe.md"),
    );
    let out = render(
        &skill,
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
    )
    .expect("a flat skill including a project-root fragment must render");
    assert_eq!(
        out, fragment,
        "a flat skill's fragment render must be byte-identical to the fragment content",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn missing_include_is_hard_render_error() {
    // ADR §5: a directory skill including a non-existent `phases/nonexistent.md` (no phases/
    // dir at all) must be a hard render error under UndefinedBehavior::Strict — never silent
    // fallback or empty content.
    let root = fresh_root("missing-include");
    write_under(
        &root,
        "skills/greeter/SKILL.md",
        "---\nname: greeter\ndescription: d.\n---\nbody",
    );

    let skill = skill_at(
        "greeter",
        "{% include \"phases/nonexistent.md\" %}",
        root.join("skills/greeter/SKILL.md"),
    );
    let result = render(
        &skill,
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
    );
    assert!(
        matches!(result, Err(WeftError::Render { .. })),
        "a missing include must be a hard WeftError::Render, not silent fallback; got: {result:?}",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn environment_missing_fragments_dir_is_ok() {
    // ADR §4: a project with NO `fragments/` directory must still build an environment — a
    // simple body (no includes) renders without error.
    let root = fresh_root("no-fragments");
    write_under(
        &root,
        "skills/greeter/SKILL.md",
        "---\nname: greeter\ndescription: d.\n---\nbody",
    );

    let skill = skill_at(
        "greeter",
        "just plain body text",
        root.join("skills/greeter/SKILL.md"),
    );
    let out = render(
        &skill,
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
    )
    .expect("a project with no fragments/ dir must still render a no-include body");
    assert_eq!(out, "just plain body text");

    drop(fs::remove_dir_all(&root));
}
