//! `plugin.yaml` merge rules: a plugin's effective info is the project's, narrowed and extended.

use super::PluginManifest;
use crate::diag::WeftError;
use crate::ir::{Parameter, ProjectInfo, Targets};
use crate::lint::info_hosts;

/// The plugin's effective [`ProjectInfo`] (plan decision 7):
/// - `targets`: absent or an empty `supported` inherits the project's; a non-empty list narrows
///   the project's effective hosts, in project order, and may not name any other host;
/// - `parameters`: merged by name; a redeclared parameter keeps its type, and an omitted or
///   `null` `default`/`description` inherits;
/// - `mcp_servers`: present (even `{}`) replaces the project's wholesale;
/// - `settings`, `ignore` and `plugin` are project-level only and cleared. `lint` is inherited.
pub(crate) fn effective_info(
    project: &ProjectInfo,
    plugin: &str,
    manifest: &PluginManifest,
) -> Result<ProjectInfo, WeftError> {
    let error = |message: String| WeftError::PluginConfig {
        plugin: plugin.to_owned(),
        message,
    };

    let targets = match manifest.targets.as_ref().map(|t| &t.supported) {
        Some(list) if !list.is_empty() => {
            let hosts: Vec<&str> = info_hosts(project).iter().map(|h| h.id).collect();
            if let Some(id) = list.iter().find(|id| !hosts.contains(&id.as_str())) {
                return Err(error(format!(
                    "targets.supported names `{id}`, which the project does not support"
                )));
            }
            Targets {
                supported: hosts
                    .into_iter()
                    .filter(|host| list.iter().any(|id| id == host))
                    .map(str::to_owned)
                    .collect(),
                overrides: project.targets.overrides.clone(),
            }
        },
        _ => project.targets.clone(),
    };

    let mut parameters = project.parameters.clone();
    for (name, declared) in &manifest.parameters {
        let merged = match parameters.get(name) {
            None => declared.clone(),
            Some(inherited) => merge_parameter(inherited, declared).ok_or_else(|| {
                error(format!(
                    "changes the type of parameter `{name}` from {} to {}",
                    type_name(inherited),
                    type_name(declared)
                ))
            })?,
        };
        parameters.insert(name.clone(), merged);
    }

    Ok(ProjectInfo {
        targets,
        parameters,
        mcp_servers: manifest
            .mcp_servers
            .clone()
            .unwrap_or_else(|| project.mcp_servers.clone()),
        settings: None,
        ignore: Vec::new(),
        plugin: None,
        ..project.clone()
    })
}

/// Overlay `declared` on `inherited`; `None` when the types differ.
fn merge_parameter(inherited: &Parameter, declared: &Parameter) -> Option<Parameter> {
    fn pick<T: Clone>(new: Option<&T>, old: Option<&T>) -> Option<T> {
        new.or(old).cloned()
    }
    Some(match (inherited, declared) {
        (
            Parameter::String {
                default: d0,
                description: s0,
            },
            Parameter::String {
                default: d1,
                description: s1,
            },
        ) => Parameter::String {
            default: pick(d1.as_ref(), d0.as_ref()),
            description: pick(s1.as_ref(), s0.as_ref()),
        },
        (
            Parameter::Bool {
                default: d0,
                description: s0,
            },
            Parameter::Bool {
                default: d1,
                description: s1,
            },
        ) => Parameter::Bool {
            default: pick(d1.as_ref(), d0.as_ref()),
            description: pick(s1.as_ref(), s0.as_ref()),
        },
        (
            Parameter::Int {
                default: d0,
                description: s0,
            },
            Parameter::Int {
                default: d1,
                description: s1,
            },
        ) => Parameter::Int {
            default: pick(d1.as_ref(), d0.as_ref()),
            description: pick(s1.as_ref(), s0.as_ref()),
        },
        _ => return None,
    })
}

/// The `type:` spelling of a parameter.
fn type_name(parameter: &Parameter) -> &'static str {
    match parameter {
        Parameter::String { .. } => "string",
        Parameter::Bool { .. } => "bool",
        Parameter::Int { .. } => "int",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::WeftError;
    use crate::ir::{Parameter, ProjectInfo, SINGLETON_KEY};
    use crate::plugin::PluginManifest;
    use crate::plugin::test_support::Tree;
    use weaft_hosts::kind::ArtifactKind;

    fn project(yaml: &str) -> ProjectInfo {
        yaml_serde::from_str(&format!("name: p\nversion: 0.1.0\n{yaml}")).unwrap()
    }

    fn manifest(yaml: &str) -> PluginManifest {
        yaml_serde::from_str(yaml).unwrap()
    }

    fn config_message(err: WeftError) -> String {
        match err {
            WeftError::PluginConfig { plugin, message } => {
                assert_eq!(plugin, "alpha");
                message
            },
            other => panic!("expected a config error, got {other:?}"),
        }
    }

    fn supported(project_yaml: &str, plugin_yaml: &str) -> Result<Vec<String>, WeftError> {
        effective_info(&project(project_yaml), "alpha", &manifest(plugin_yaml))
            .map(|info| info.targets.supported)
    }

    #[test]
    fn targets_narrow_only() {
        let two = "targets:\n  supported: [claude-code, cursor]\n  cursor: {x: 1}\n";
        for inherit in ["{}", "targets: {}", "targets: {supported: []}"] {
            assert_eq!(
                supported(two, inherit).unwrap(),
                ["claude-code", "cursor"],
                "{inherit}"
            );
        }
        assert_eq!(
            supported(two, "targets: {supported: [cursor]}").unwrap(),
            ["cursor"]
        );
        assert_eq!(
            supported(two, "targets: {supported: [cursor, claude-code]}").unwrap(),
            ["claude-code", "cursor"]
        );
        assert_eq!(
            config_message(supported(two, "targets: {supported: [codex]}").unwrap_err()),
            "targets.supported names `codex`, which the project does not support"
        );
        let info = effective_info(
            &project(two),
            "alpha",
            &manifest("targets: {supported: [cursor]}"),
        )
        .unwrap();
        assert!(info.targets.overrides.contains_key("cursor"));

        assert_eq!(
            supported("", "targets: {supported: [codex]}").unwrap(),
            ["codex"]
        );
        assert!(supported("", "{}").unwrap().is_empty());
        assert_eq!(
            config_message(supported("", "targets: {supported: [pi]}").unwrap_err()),
            "targets.supported names `pi`, which the project does not support"
        );
        let err = supported("", "targets: {supported: [nope]}").unwrap_err();
        assert!(config_message(err).contains("`nope`"));
    }

    #[test]
    fn params_merge_by_name() {
        let base = "parameters:\n  tone:\n    type: string\n    default: friendly\n    description: Voice\n";
        let merged = |plugin: &str| effective_info(&project(base), "alpha", &manifest(plugin));

        let info = merged("parameters:\n  tone: {type: string, default: formal}\n").unwrap();
        assert!(matches!(
            &info.parameters["tone"],
            Parameter::String { default: Some(d), description: Some(v) } if d == "formal" && v == "Voice"
        ));

        let info = merged("parameters:\n  tone: {type: string, description: null}\n").unwrap();
        assert!(matches!(
            &info.parameters["tone"],
            Parameter::String { default: Some(d), description: Some(v) } if d == "friendly" && v == "Voice"
        ));

        let err = merged("parameters:\n  tone: {type: bool}\n").unwrap_err();
        assert_eq!(
            config_message(err),
            "changes the type of parameter `tone` from string to bool"
        );

        let info = merged("parameters:\n  extra: {type: bool}\n").unwrap();
        assert!(matches!(
            &info.parameters["extra"],
            Parameter::Bool { default: None, .. }
        ));
        assert!(info.parameters.contains_key("tone"));
    }

    #[test]
    fn int_and_bool_params_overlay_default_and_keep_inherited_description() {
        let base = "parameters:\n  retries: {type: int, default: 3, description: Attempts}\n  verbose: {type: bool, default: false, description: Noise}\n";
        let merged = |plugin: &str| effective_info(&project(base), "alpha", &manifest(plugin));

        let info = merged("parameters:\n  retries: {type: int, default: 5}\n").unwrap();
        assert!(matches!(
            &info.parameters["retries"],
            Parameter::Int { default: Some(5), description: Some(d) } if d == "Attempts"
        ));

        let info = merged("parameters:\n  retries: {type: int, description: Tries}\n").unwrap();
        assert!(matches!(
            &info.parameters["retries"],
            Parameter::Int { default: Some(3), description: Some(d) } if d == "Tries"
        ));

        let info = merged("parameters:\n  verbose: {type: bool, default: true}\n").unwrap();
        assert!(matches!(
            &info.parameters["verbose"],
            Parameter::Bool { default: Some(true), description: Some(d) } if d == "Noise"
        ));

        let err = merged("parameters:\n  retries: {type: string}\n").unwrap_err();
        assert_eq!(
            config_message(err),
            "changes the type of parameter `retries` from int to string"
        );
    }

    #[test]
    fn effective_info_drops_project_only_keys() {
        let info = effective_info(
            &project("settings: {a: 1}\nignore: [x]\nplugin: {name: id}\nlint: {}\n"),
            "alpha",
            &manifest("{}"),
        )
        .unwrap();
        assert!(info.settings.is_none() && info.ignore.is_empty() && info.plugin.is_none());
        assert!(
            info.lint.is_some(),
            "a plugin inherits the project's lint block (A3)"
        );
    }

    fn server_names(artifacts: &[crate::ir::Artifact]) -> Option<Vec<String>> {
        let mcp: Vec<_> = artifacts
            .iter()
            .filter(|a| a.kind == ArtifactKind::McpServer)
            .collect();
        assert!(mcp.len() <= 1);
        mcp.first().map(|a| {
            a.frontmatter.fields[SINGLETON_KEY]["mcpServers"]
                .as_mapping()
                .unwrap()
                .keys()
                .map(|k| k.as_str().unwrap().to_owned())
                .collect()
        })
    }

    #[test]
    fn mcp_servers_replace_wholesale() {
        let tree = Tree::collection("mcp", "mcp_servers:\n  fs: {command: npx}\n");
        tree.prose("plugins/alpha/skills/a.md")
            .file("plugins/beta/plugin.yaml", "mcp_servers: {}\n")
            .file(
                "plugins/gamma/plugin.yaml",
                "mcp_servers:\n  git: {command: git}\n",
            );
        let project = tree.load().unwrap();
        assert_eq!(server_names(&project.artifacts), None);
        let plugins = &project.collection.as_ref().unwrap().plugins;
        assert_eq!(server_names(&plugins[0].artifacts), Some(vec!["fs".into()]));
        assert_eq!(server_names(&plugins[1].artifacts), None);
        assert_eq!(
            server_names(&plugins[2].artifacts),
            Some(vec!["git".into()])
        );
        assert!(plugins[1].info.mcp_servers.is_empty());
    }
}
