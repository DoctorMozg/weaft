//! Artifacts synthesized from the manifest's declared singleton sections.

use crate::ir::{Artifact, ProjectInfo};
use weaft_hosts::kind::ArtifactKind;

/// Synthesize the project-level singleton config artifacts for the sections the manifest declares
/// (C-SOURCE-LAYOUT), each packed under [`crate::ir::SINGLETON_KEY`].
///
/// A flat project gets `mcp_servers`, `settings`, `plugin` and `ignore`, in that order. A
/// collection's project level gets only `settings` and `ignore`: each plugin carries its own
/// `McpServer` ([`plugin_singletons`]), and the `Plugin` singleton is never synthesized
/// (ADR-0010).
pub(crate) fn project_singletons(info: &ProjectInfo, collection: bool) -> Vec<Artifact> {
    if collection {
        [settings_singleton(info), ignore_singleton(info)]
            .into_iter()
            .flatten()
            .collect()
    } else {
        [
            mcp_singleton(info),
            settings_singleton(info),
            plugin_singleton(info),
            ignore_singleton(info),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// A plugin's singletons, from its effective info: one `McpServer` at most.
pub(crate) fn plugin_singletons(effective: &ProjectInfo) -> Vec<Artifact> {
    mcp_singleton(effective).into_iter().collect()
}

/// Aggregate every declared server into one `McpServer` artifact in the `.mcp.json` shape,
/// `{ "mcpServers": { "<name>": <decl>, ... } }`.
///
/// Only claude-code emits `McpServer`, so only its shape exists. It is one artifact because the
/// cell is merge:false and several would concatenate into invalid JSON. `BTreeMap` iteration is
/// key-sorted, which keeps the order deterministic (C-DETERMINISM).
fn mcp_singleton(info: &ProjectInfo) -> Option<Artifact> {
    if info.mcp_servers.is_empty() {
        return None;
    }
    let servers: yaml_serde::Mapping = info
        .mcp_servers
        .iter()
        .map(|(name, value)| (yaml_serde::Value::String(name.clone()), value.clone()))
        .collect();
    let mut envelope = yaml_serde::Mapping::new();
    envelope.insert(
        yaml_serde::Value::String("mcpServers".to_string()),
        yaml_serde::Value::Mapping(servers),
    );
    Some(Artifact::from_singleton(
        ArtifactKind::McpServer,
        "mcp",
        yaml_serde::Value::Mapping(envelope),
    ))
}

fn settings_singleton(info: &ProjectInfo) -> Option<Artifact> {
    info.settings.as_ref().map(|settings| {
        Artifact::from_singleton(ArtifactKind::Settings, "settings", settings.clone())
    })
}

fn plugin_singleton(info: &ProjectInfo) -> Option<Artifact> {
    info.plugin.as_ref().map(|plugin| {
        // Re-serialize the typed PluginIdentity back to an opaque value so the serialize stage
        // treats every singleton's payload uniformly. A serialize failure here is a logic bug
        // (PluginIdentity is a plain struct of serializable fields), not a user-input error.
        let value =
            yaml_serde::to_value(plugin).expect("PluginIdentity serializes to a YAML value");
        Artifact::from_singleton(ArtifactKind::Plugin, &plugin.name, value)
    })
}

fn ignore_singleton(info: &ProjectInfo) -> Option<Artifact> {
    if info.ignore.is_empty() {
        return None;
    }
    let value =
        yaml_serde::to_value(&info.ignore).expect("ignore patterns serialize to a YAML sequence");
    Some(Artifact::from_singleton(
        ArtifactKind::Ignore,
        "ignore",
        value,
    ))
}
