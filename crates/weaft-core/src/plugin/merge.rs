//! `plugin.yaml` merge rules: a plugin's effective info is the project's, narrowed and extended.

use crate::diag::WeftError;
use crate::ir::{Parameter, PluginManifest, ProjectInfo, Targets, info_hosts};

/// The plugin's effective [`ProjectInfo`] (ADR-0012 item 6, ADR-0013 item 9 for settings):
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
#[path = "merge_tests.rs"]
mod tests;
