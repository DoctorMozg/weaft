use super::{Placement, Scope, resolve};
use crate::ir::{Artifact, ArtifactMeta, Targets};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::capability::{self, Disposition, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;

fn artifact(kind: ArtifactKind, name: &str) -> Artifact {
    Artifact {
        kind,
        frontmatter: ArtifactMeta {
            name: name.to_owned(),
            description: String::new(),
            targets: Targets::default(),
            when: None,
            kind_override: None,
            fields: BTreeMap::new(),
        },
        body: String::new(),
        source_path: PathBuf::from("plugins/p/hooks/hooks.json"),
    }
}

fn hook() -> Artifact {
    artifact(ArtifactKind::Hook, "hooks")
}

fn every_host() -> Vec<&'static HostCapabilities> {
    capability::all()
        .iter()
        .copied()
        .chain([&capability::PI_SUBAGENTS])
        .collect()
}

const PLUGIN: Scope<'static> = Scope::Package { plugin: Some("p") };

#[test]
fn plugin_hook_resolves_native_package_on_claude_and_codex() {
    for id in ["claude-code", "codex"] {
        let host = capability::by_id(id).unwrap();
        let resolved = resolve(&hook(), host, PLUGIN);
        assert_eq!(resolved.disposition, Disposition::Native, "{id}");
        assert_eq!(resolved.placement, Placement::Package, "{id}");
        assert_eq!(resolved.effective_kind, ArtifactKind::Hook, "{id}");
        assert_eq!(resolved.layout.path_template, "hooks/hooks.json", "{id}");
        assert!(!resolved.layout.merge, "{id}");
        assert_eq!(resolved.plugin, Some("p"), "{id}");
        assert!(resolved.writes_file(), "{id}");
    }
}

// Preservation: passes before and after the change.
#[test]
fn project_scope_hook_drops_on_every_host() {
    for host in every_host() {
        let resolved = resolve(&hook(), host, Scope::Project);
        assert_eq!(resolved.disposition, Disposition::Drop, "{}", host.id);
        assert_eq!(resolved.placement, Placement::Drop, "{}", host.id);
        assert!(!resolved.writes_file(), "{}", host.id);
    }
}

// Preservation: a project-level artifact in a collection goes through project resolution.
#[test]
fn project_level_package_hook_drops_on_every_host() {
    for host in every_host() {
        let resolved = resolve(&hook(), host, Scope::Package { plugin: None });
        assert_eq!(resolved.disposition, Disposition::Drop, "{}", host.id);
        assert_eq!(resolved.placement, Placement::Drop, "{}", host.id);
        assert_eq!(resolved.plugin, None, "{}", host.id);
    }
}

// Preservation: hosts without a public hook package cell keep dropping plugin hooks.
#[test]
fn plugin_hook_drops_on_hosts_without_a_hook_package_cell() {
    let hosts = ["cursor", "agents-md", "opencode", "pi", "antigravity"]
        .map(|id| capability::by_id(id).unwrap())
        .into_iter()
        .chain([&capability::PI_SUBAGENTS]);
    for host in hosts {
        let resolved = resolve(&hook(), host, PLUGIN);
        assert_eq!(resolved.placement, Placement::Drop, "{}", host.id);
        assert_eq!(resolved.disposition, Disposition::Drop, "{}", host.id);
        assert!(!resolved.writes_file(), "{}", host.id);
    }
}

// Preservation: kinds whose project cell is already Native resolve as before.
#[test]
fn existing_native_plugin_kinds_are_unchanged() {
    let claude = capability::by_id("claude-code").unwrap();
    for (kind, layout) in [
        (ArtifactKind::Skill, "skills/{name}/SKILL.md"),
        (ArtifactKind::Subagent, "agents/{name}.md"),
        (ArtifactKind::McpServer, ".mcp.json"),
    ] {
        let resolved = resolve(&artifact(kind, "x"), claude, PLUGIN);
        assert_eq!(resolved.disposition, Disposition::Native, "{kind:?}");
        assert_eq!(resolved.placement, Placement::Package, "{kind:?}");
        assert_eq!(resolved.layout.path_template, layout, "{kind:?}");
    }
    let cursor = capability::by_id("cursor").unwrap();
    let rule = resolve(&artifact(ArtifactKind::Skill, "x"), cursor, PLUGIN);
    assert_eq!(rule.disposition, Disposition::Native);
    assert_eq!(rule.layout.path_template, "rules/{name}.mdc");
}
