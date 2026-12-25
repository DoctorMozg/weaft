//! Folder-by-kind parsing + per-file `kind:` frontmatter override.
//!
//! These tests drive the whole [`load_project`] path against a real on-disk project tree built
//! in a temp dir:
//! - kind-folders beyond `skills/`/`agents/` (here `instructions/`) load via
//!   [`weaft_hosts::kind::ArtifactKind::from_folder`];
//! - a `kind:` frontmatter override reclassifies a file regardless of its folder;
//! - the final `artifacts` vec is sorted deterministically by `(kind.index(), source_path)`;
//! - an unknown top-level folder is ignored, not an error;
//! - a malformed `kind:` value is a parse error (closed-set serde rejection or the new
//!   `InvalidKindOverride` diagnostic).
//!
//! They are integration-style (build a project dir, call the public `load_project`) so they
//! assert observable behavior rather than internal loader shape. The temp-dir scaffolding follows
//! the existing project convention (`std::env::temp_dir()` + a process-id tag; see
//! `crates/weaft-cli/tests/cli_tests.rs` / `fs.rs`), with a per-test sub-tag because several
//! tests in this binary share one PID.

use super::*;
use crate::ir::Artifact;
use std::fs;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

/// A fresh, empty project directory unique to `(tag, pid)`. Removed first so a re-run after a
/// crash starts clean; the caller writes `weaft.yaml` + kind-folders into it.
fn fresh_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weaft-parse-{}-{}", tag, std::process::id()));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).expect("create temp project dir");
    fs::write(dir.join(MANIFEST_NAME), "name: demo\nversion: 0.1.0\n").expect("write weaft.yaml");
    dir
}

/// Write `relative/path.md` under `root`, creating parent folders as needed.
fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create kind folder");
    }
    fs::write(&path, contents).expect("write artifact file");
}

/// The single artifact named `name`, panicking if absent — keeps assertions terse.
fn artifact_named<'a>(project: &'a Project, name: &str) -> &'a Artifact {
    project
        .artifacts
        .iter()
        .find(|a| a.frontmatter.name == name)
        .unwrap_or_else(|| panic!("no artifact named {name:?} in parsed project"))
}

#[test]
fn instructions_folder_yields_instruction_kind_artifact() {
    // C-SOURCE-LAYOUT: a file under instructions/ must load as an Instruction-kind artifact,
    // not be ignored.
    let root = fresh_project("instructions");
    write_file(
        &root,
        "instructions/overview.md",
        "---\nname: overview\ndescription: House rules.\n---\nAlways be careful.\n",
    );

    let project = load_project(&root).expect("project with instructions/ must load");
    let overview = artifact_named(&project, "overview");
    assert_eq!(
        overview.kind,
        ArtifactKind::Instruction,
        "a file under instructions/ must be classified Instruction (folder-by-kind)",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn kind_override_reclassifies_a_file_against_its_folder() {
    // C-SOURCE-LAYOUT: a `kind:` frontmatter override wins over the containing folder. A file
    // in skills/ declaring `kind: subagent` must end up Subagent-kind.
    let root = fresh_project("override");
    write_file(
        &root,
        "skills/actually-an-agent.md",
        "---\nname: actually-an-agent\ndescription: Lives in skills/ but is a subagent.\nkind: subagent\n---\nReview code.\n",
    );

    let project = load_project(&root).expect("project must load");
    let artifact = artifact_named(&project, "actually-an-agent");
    assert_eq!(
        artifact.kind,
        ArtifactKind::Subagent,
        "a `kind: subagent` override must reclassify a file living under skills/",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn artifacts_are_sorted_by_kind_index_then_path_deterministically() {
    // C-DETERMINISM: regardless of read_dir order, the artifacts vec is sorted by
    // (kind.index(), source_path). Instruction (index 0) precedes Skill (index 1); within a
    // kind, source paths sort lexically. Two skills authored with names that sort opposite to
    // their would-be insertion order pin the path-level tiebreak.
    let root = fresh_project("ordering");
    // Create in an order that is NOT the expected output order:
    // a later-sorting skill first, an instruction last.
    write_file(
        &root,
        "skills/zeta.md",
        "---\nname: zeta\ndescription: z.\n---\nZ body.\n",
    );
    write_file(
        &root,
        "skills/alpha.md",
        "---\nname: alpha\ndescription: a.\n---\nA body.\n",
    );
    write_file(
        &root,
        "instructions/house-rules.md",
        "---\nname: house-rules\ndescription: rules.\n---\nBe careful.\n",
    );

    let project = load_project(&root).expect("project must load");
    let order: Vec<(ArtifactKind, &str)> = project
        .artifacts
        .iter()
        .map(|a| (a.kind, a.frontmatter.name.as_str()))
        .collect();

    assert_eq!(
        order,
        [
            (ArtifactKind::Instruction, "house-rules"),
            (ArtifactKind::Skill, "alpha"),
            (ArtifactKind::Skill, "zeta"),
        ],
        "artifacts must be sorted by (kind.index(), source_path), not by read_dir order",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn unknown_top_level_folder_is_ignored_while_known_kind_folders_load() {
    // Two-part contract: (a) a folder that maps to no kind (e.g. random/) is silently skipped,
    // and (b) the v2 prose folders beyond skills/agents (here instructions/) DO load. Binding
    // both into one expected-set assertion means the test only passes when the loader
    // loads instructions/ AND ignores random/.
    let root = fresh_project("unknown-folder");
    write_file(
        &root,
        "skills/real.md",
        "---\nname: real\ndescription: a real skill.\n---\nReal body.\n",
    );
    write_file(
        &root,
        "instructions/house-rules.md",
        "---\nname: house-rules\ndescription: must load.\n---\nRules.\n",
    );
    write_file(
        &root,
        "random/stray.md",
        "---\nname: stray\ndescription: should be ignored.\n---\nIgnored.\n",
    );

    let project = load_project(&root)
        .expect("an unknown top-level folder must be ignored, not fail the load");
    let mut names: Vec<&str> = project
        .artifacts
        .iter()
        .map(|a| a.frontmatter.name.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["house-rules", "real"],
        "instructions/ and skills/ must load; random/ must be ignored entirely",
    );
    assert!(
        !names.contains(&"stray"),
        "a file under an unknown folder (random/) must never be loaded",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn malformed_kind_override_is_a_parse_error() {
    // A `kind:` value outside the closed ArtifactKind set must fail the load, never default.
    let root = fresh_project("bad-kind");
    write_file(
        &root,
        "skills/broken.md",
        "---\nname: broken\ndescription: bad kind value.\nkind: wizard\n---\nBody.\n",
    );

    let err = load_project(&root).unwrap_err();
    let WeftError::Frontmatter { path, label, .. } = err else {
        panic!("expected a frontmatter error, got {err:?}");
    };
    assert_eq!(path, root.join("skills/broken.md"));
    assert_eq!(
        label,
        "kind: unknown variant `wizard`, expected one of `instruction`, `skill`, `subagent`, \
         `command`, `mcp_server`, `settings`, `plugin`, `hook`, `ignore` at line 3 column 7",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn when_on_a_kind_without_conditions_is_a_frontmatter_error() {
    use miette::Diagnostic;
    let cases = [
        ("ignore", "`when` is not supported for ignore"),
        ("settings", "`when` is not supported for settings"),
        ("mcp_server", "`when` is not supported for mcp_server"),
        ("plugin", "`when` is not supported for plugin"),
    ];
    for (kind, label) in cases {
        let root = fresh_project(&format!("when-{kind}"));
        write_file(
            &root,
            "skills/cond.md",
            &format!("---\nname: cond\ndescription: d.\nkind: {kind}\nwhen: host.ok\n---\nBody.\n"),
        );

        let err = load_project(&root).expect_err(kind);
        assert_eq!(
            err.to_string(),
            format!(
                "invalid frontmatter in {}",
                root.join("skills").join("cond.md").display()
            ),
            "{kind}",
        );
        let labels: Vec<_> = err
            .labels()
            .expect("frontmatter errors carry a label")
            .map(|l| l.label().map(str::to_owned))
            .collect();
        assert_eq!(labels, [Some(label.to_owned())], "{kind}");

        drop(fs::remove_dir_all(&root));
    }
}

#[test]
fn missing_manifest_names_the_resolved_manifest_path() {
    let dir = fresh_project("no-manifest");
    fs::remove_file(dir.join(MANIFEST_NAME)).unwrap();

    for given in [dir.clone(), dir.join(MANIFEST_NAME)] {
        let err = load_project(&given).expect_err("no manifest on disk");
        assert_eq!(
            err.to_string(),
            format!(
                "could not find weaft.yaml at {}",
                dir.join(MANIFEST_NAME).display()
            ),
        );
    }

    drop(fs::remove_dir_all(&dir));
}
