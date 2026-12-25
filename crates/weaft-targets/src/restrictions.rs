//! Subagent restriction checks shared by the hosts that cannot represent a tool boundary.

use weaft_core::diag::{FieldPath, WeftError};
use weaft_core::ir::Artifact;
use weaft_core::pipeline::overrides::OverrideView;

/// Top-level keys that configure a subagent's callable tool boundary.
const RESTRICTION_KEYS: &[&str] = &[
    "allowedTools",
    "allowed_tools",
    "allowed-tools",
    "disabledTools",
    "disallowedTools",
    "disallowed_tools",
    "disallowed-tools",
    "inheritMcp",
    "inheritCustomizations",
    "mcpServers",
    "mcp_servers",
    "mcpDirectTools",
    "excludeTools",
    "allowNestedSubagents",
    "allowedAgents",
    "maxSubagentDepth",
    "permission",
    "permissions",
    "toolBudget",
    "mutationTools",
    "disabled",
    "commandExecutionPolicy",
    "extensions",
    "subagentOnlyExtensions",
];

/// One authored subagent position a host cannot represent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rejection {
    pub(crate) path: FieldPath,
    pub(crate) reason: String,
}

/// Every top-level restriction key and every `targets.<host>` leaf outside `admitted`, direct or
/// conditional, active or not, in authored order. `view` must be the artifact's view for `host`;
/// a raw key the view does not account for stays rejected, so an unselected block stays closed.
pub(crate) fn agent_rejections(
    host: &str,
    artifact: &Artifact,
    view: &OverrideView,
    admitted: &[&str],
) -> Vec<Rejection> {
    let rejection = |path: FieldPath, what: &str| {
        let reason = format!("cannot represent the authored `{path}` {what}");
        Rejection { path, reason }
    };
    let mut out: Vec<Rejection> = RESTRICTION_KEYS
        .iter()
        .filter(|key| artifact.frontmatter.fields.contains_key(**key))
        .map(|key| rejection(FieldPath::top_level(key), "restriction"))
        .collect();
    let Some(block) = artifact.frontmatter.targets.override_for(host) else {
        return out;
    };
    let Some(mapping) = block.as_mapping() else {
        out.push(rejection(FieldPath::block(host), "block"));
        return out;
    };
    if !admitted.is_empty() {
        out.extend(metadata_rejections(host, mapping, view, admitted));
        return out;
    }
    if mapping.is_empty() {
        return out;
    }
    for key in mapping.keys() {
        match key.as_str() {
            Some("when") => {},
            Some(key)
                if view
                    .leaves()
                    .iter()
                    .any(|leaf| leaf.param.is_none() && leaf.key == key) => {},
            Some(key) => out.push(rejection(
                FieldPath::override_leaf(host, None, key),
                "subagent override",
            )),
            None => out.push(rejection(FieldPath::block(host), "block key")),
        }
    }
    out.extend(
        view.leaves()
            .iter()
            .map(|leaf| rejection(leaf.field_path(), "subagent override")),
    );
    // A host that admits nothing keeps even an empty `when` mapping closed.
    if out.is_empty() && mapping.contains_key("when") {
        out.push(rejection(
            FieldPath::when_container(host),
            "subagent override",
        ));
    }
    out
}

/// Reconcile raw positions against the view, including branches that have no effective writes.
fn metadata_rejections(
    host: &str,
    mapping: &yaml_serde::Mapping,
    view: &OverrideView,
    admitted: &[&str],
) -> Vec<Rejection> {
    let mut out = Vec::new();
    let mut reported = std::collections::BTreeSet::new();
    let mut reject = |path: FieldPath, what: &str| {
        if reported.insert(path.clone()) {
            let reason = format!("cannot represent the authored `{path}` {what}");
            out.push(Rejection { path, reason });
        }
    };
    let matches = |path: &FieldPath, key: &str, value: &yaml_serde::Value| {
        admitted.contains(&key)
            && view
                .leaves()
                .iter()
                .any(|leaf| leaf.host == host && leaf.field_path() == *path && leaf.value == *value)
    };
    for (key, value) in mapping {
        match key.as_str() {
            Some("when") => {
                let Some(branches) = value.as_mapping() else {
                    reject(FieldPath::when_container(host), "conditional container");
                    continue;
                };
                for (name, branch) in branches {
                    let Some(name) = name.as_str() else {
                        reject(FieldPath::when_container(host), "conditional container");
                        continue;
                    };
                    let Some(fields) = branch.as_mapping() else {
                        reject(FieldPath::when_branch(host, name), "conditional branch");
                        continue;
                    };
                    for (key, value) in fields {
                        let Some(key) = key.as_str() else {
                            reject(FieldPath::when_branch(host, name), "conditional branch");
                            continue;
                        };
                        let path = FieldPath::override_leaf(host, Some(name), key);
                        if key == "when" || !matches(&path, key, value) {
                            reject(path, "subagent override");
                        }
                    }
                }
            },
            Some(key) => {
                let path = FieldPath::override_leaf(host, None, key);
                if !matches(&path, key, value) {
                    reject(path, "subagent override");
                }
            },
            None => reject(FieldPath::block(host), "block key"),
        }
    }
    out
}

/// Reject the first unsupported configuration that can alter an agent's callable tool boundary,
/// keeping its authored position typed.
pub(crate) fn reject_agent_overrides(
    host: &'static str,
    artifact: &Artifact,
    view: &OverrideView,
    admitted: &[&str],
) -> Result<(), WeftError> {
    match agent_rejections(host, artifact, view, admitted)
        .into_iter()
        .next()
    {
        Some(Rejection { path, reason }) => Err(WeftError::AgentOverride {
            host,
            artifact: artifact.frontmatter.name.clone(),
            path,
            reason,
        }),
        None => Ok(()),
    }
}
