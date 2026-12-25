//! Manifest singleton synthesis — settings / mcp_servers / ignore / plugin.
//!
//! After parsing `weaft.yaml` info, [`load_project`] must synthesize singleton config artifacts
//! and append them to `project.artifacts` — but **only when the manifest actually declares them**
//! (absence means no synthetic artifact, so no later drop-warning flood):
//! - one `McpServer`-kind artifact aggregating every `mcp_servers` entry under one `mcpServers`
//!   envelope (the host `.mcp.json` shape — every server nested under its name key);
//! - one `Settings` artifact iff `info.settings.is_some()`;
//! - one `Plugin` artifact iff `info.plugin.is_some()`;
//! - one `Ignore` artifact iff `!info.ignore.is_empty()`.
//!
//! Each synthetic artifact packs its opaque value via `Artifact::from_singleton`, which stores it
//! in `frontmatter.fields["__singleton"]` (the JSON serializer's read site).
//!
//! These are integration-style: they author a real `weaft.yaml` (with at least one skill so the
//! project is valid) in a temp dir and call the public [`load_project`], asserting observable
//! behavior. The "absent" case pins that undeclared singletons never yield a synthetic artifact.
//! Temp-dir scaffolding follows the project convention
//! (`std::env::temp_dir()` + a process-id tag) used by `v2_folder_kind_tests` above, with a
//! per-test sub-tag since this binary's tests share one PID.

use super::*;
use crate::ir::Artifact;
use std::fs;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

/// The documented `frontmatter.fields` key under which `Artifact::from_singleton` packs the
/// opaque singleton value. Kept in lockstep with the IR-level test in `ir.rs`.
const SINGLETON_KEY: &str = "__singleton";

/// A fresh, empty project directory unique to `(tag, pid)`. Unlike `v2_folder_kind_tests`'
/// `fresh_project`, this does NOT write a `weaft.yaml` — the singleton tests own the full
/// manifest contents (they vary the `mcp_servers`/`settings`/… declarations). Removed first so
/// a re-run after a crash starts clean.
fn fresh_project_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weaft-singleton-{}-{}", tag, std::process::id()));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).expect("create temp project dir");
    dir
}

/// Write `relative/path` under `root`, creating parent folders as needed.
fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent folder");
    }
    fs::write(&path, contents).expect("write file");
}

/// Write a full `weaft.yaml` plus one valid skill so the project loads (a project needs at
/// least one artifact to be meaningful, and several tests assert "no *singleton* artifacts" —
/// the skill keeps that distinct from "empty project").
fn project_with_manifest(tag: &str, manifest_yaml: &str) -> PathBuf {
    let root = fresh_project_dir(tag);
    write_file(&root, MANIFEST_NAME, manifest_yaml);
    write_file(
        &root,
        "skills/keep.md",
        "---\nname: keep\ndescription: keeps the project non-empty.\n---\nBody.\n",
    );
    root
}

/// Every artifact of a given kind, in `project.artifacts` order.
fn of_kind(project: &Project, kind: ArtifactKind) -> Vec<&Artifact> {
    project
        .artifacts
        .iter()
        .filter(|a| a.kind == kind)
        .collect()
}

#[test]
fn mcp_servers_aggregate_into_one_artifact_under_the_mcp_servers_envelope() {
    // Correctness pin (was the per-entry bug): Claude Code's `.mcp.json` is ONE document with a
    // top-level `mcpServers` object nesting every server under its name key. So ALL declared
    // `mcp_servers` entries must aggregate into a SINGLE McpServer artifact whose `__singleton`
    // value is `{ mcpServers: { <name>: <decl>, ... } }` — never one artifact per entry (that
    // dropped the server name and concatenated invalid JSON). Two entries → one artifact whose
    // envelope carries both server keys (BTreeMap order: "fs" before "search").
    let manifest = "\
name: demo
version: 0.1.0
mcp_servers:
  fs:
    command: fs-server
  search:
    command: search-server
";
    let root = project_with_manifest("two-mcp", manifest);

    let project = load_project(&root).expect("manifest with mcp_servers must load");
    let mcp = of_kind(&project, ArtifactKind::McpServer);
    assert_eq!(
        mcp.len(),
        1,
        "all mcp_servers entries must aggregate into exactly ONE McpServer artifact",
    );

    let singleton =
        mcp[0].frontmatter.fields.get(SINGLETON_KEY).expect(
            "the aggregated McpServer artifact must carry its document under `__singleton`",
        );
    let servers = singleton
        .as_mapping()
        .and_then(|m| m.get(yaml_serde::Value::String("mcpServers".to_string())))
        .and_then(yaml_serde::Value::as_mapping)
        .expect("the singleton value must wrap the servers under a top-level `mcpServers` key");

    let names: Vec<&str> = servers
        .keys()
        .filter_map(yaml_serde::Value::as_str)
        .collect();
    assert_eq!(
        names,
        ["fs", "search"],
        "the `mcpServers` envelope must contain every declared server keyed by its name",
    );

    // Each server's declaration must survive verbatim under its name (the value the JSON
    // serializer later frames as `{"mcpServers":{"fs":{...},"search":{...}}}`).
    let fs_decl = servers
        .get(yaml_serde::Value::String("fs".to_string()))
        .and_then(yaml_serde::Value::as_mapping)
        .expect("the `fs` server's declaration must be nested under its name key");
    assert_eq!(
        fs_decl
            .get(yaml_serde::Value::String("command".to_string()))
            .and_then(yaml_serde::Value::as_str),
        Some("fs-server"),
        "each server's declared fields must be preserved verbatim under its name key",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn flat_ignores_malformed_marketplace() {
    let summary = |p: &Project| -> Vec<(ArtifactKind, String)> {
        p.artifacts
            .iter()
            .map(|a| (a.kind, a.frontmatter.name.clone()))
            .collect()
    };
    let bare = project_with_manifest("mkt-bare", "name: demo\nversion: 0.1.0\n");
    let expected = summary(&load_project(&bare).unwrap());
    for (tag, value) in [("mkt-num", "7"), ("mkt-map", "{foo: 1}")] {
        let root = project_with_manifest(
            tag,
            &format!("name: demo\nversion: 0.1.0\nmarketplace: {value}\n"),
        );
        let project = load_project(&root).expect("a flat project ignores marketplace:");
        assert_eq!(summary(&project), expected, "marketplace: {value}");
        drop(fs::remove_dir_all(&root));
    }
    drop(fs::remove_dir_all(&bare));
}

#[test]
fn absent_singletons_synthesize_no_artifacts() {
    // Pin: a manifest declaring NONE of settings/mcp_servers/ignore/plugin must produce
    // ZERO synthetic artifacts of those four kinds — absence means no artifact, hence no later
    // drop-warning flood. Only the file-backed skill remains.
    let manifest = "name: demo\nversion: 0.1.0\n";
    let root = project_with_manifest("no-singletons", manifest);

    let project = load_project(&root).expect("bare manifest must load");
    for kind in [
        ArtifactKind::McpServer,
        ArtifactKind::Settings,
        ArtifactKind::Plugin,
        ArtifactKind::Ignore,
    ] {
        assert!(
            of_kind(&project, kind).is_empty(),
            "no {kind:?} artifact may be synthesized when the manifest does not declare it",
        );
    }
    // Sanity: the file-backed skill is still there, so "no singletons" is not "no artifacts".
    assert_eq!(
        of_kind(&project, ArtifactKind::Skill).len(),
        1,
        "the file-backed skill must still load alongside the (absent) singletons",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn settings_singleton_round_trips_into_one_artifact_under_documented_key() {
    // A `settings:` block synthesizes exactly one Settings artifact, and its packed value
    // (via from_singleton's `__singleton` storage key) equals the declared YAML mapping
    // byte-for-byte — the value the JSON serializer emits as the document.
    let manifest = "\
name: demo
version: 0.1.0
settings:
  theme: dark
  telemetry: false
";
    let root = project_with_manifest("settings", manifest);

    let project = load_project(&root).expect("manifest with settings must load");
    let settings = of_kind(&project, ArtifactKind::Settings);
    assert_eq!(
        settings.len(),
        1,
        "a single `settings:` block must synthesize exactly one Settings artifact",
    );

    let packed = settings[0]
        .frontmatter
        .fields
        .get(SINGLETON_KEY)
        .expect("the Settings artifact must carry its value under the `__singleton` key");
    let expected: yaml_serde::Value = yaml_serde::from_str("theme: dark\ntelemetry: false\n")
        .expect("expected settings YAML must parse");
    assert_eq!(
        packed, &expected,
        "the packed settings value must round-trip the declared YAML mapping exactly",
    );

    drop(fs::remove_dir_all(&root));
}

#[test]
fn declared_plugin_and_ignore_each_synthesize_exactly_one_artifact() {
    // The remaining two conditional singletons: a `plugin:` block → exactly one Plugin
    // artifact; a non-empty `ignore:` list → exactly one Ignore artifact. Pinning both in one
    // test guards the `is_some()` / `!is_empty()` synthesis conditions together.
    let manifest = "\
name: demo
version: 0.1.0
ignore:
  - target/
  - .git/
plugin:
  name: demo-plugin
  version: 1.0.0
";
    let root = project_with_manifest("plugin-ignore", manifest);

    let project = load_project(&root).expect("manifest with plugin + ignore must load");
    assert_eq!(
        of_kind(&project, ArtifactKind::Plugin).len(),
        1,
        "a declared `plugin:` block must synthesize exactly one Plugin artifact",
    );
    assert_eq!(
        of_kind(&project, ArtifactKind::Ignore).len(),
        1,
        "a non-empty `ignore:` list must synthesize exactly one Ignore artifact",
    );

    drop(fs::remove_dir_all(&root));
}
