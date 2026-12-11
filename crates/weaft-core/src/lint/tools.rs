//! Tool-allowlist lint (ADR-0008). A subagent's `tools` list restricts what it may run; on a host
//! whose subagent field map has no tool-allowlist field, the list is dropped and the subagent runs
//! with the host's default tools. That is fail-open, so it is announced rather than left silent.

use crate::diag::Diagnostic;
use crate::ir::Project;
use weaft_hosts::capability::Disposition;
use weaft_hosts::kind::ArtifactKind;

const NOT_ENFORCED: &str = "weaft::lint::tools_not_enforced";

pub fn check(project: &Project) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for agent in project.agents() {
        if !has_tools(agent.frontmatter.fields.get("tools")) {
            continue;
        }
        for host in super::artifact_hosts(project, &agent.frontmatter.targets) {
            let cell = host.kinds.get(ArtifactKind::Subagent);
            // A dropped subagent already gets its own `dropped` warning.
            if cell.disposition != Disposition::Native {
                continue;
            }
            let emits_tools = cell
                .field_map
                .0
                .iter()
                .any(|rule| rule.emitted.is_some() && rule.canonical.key() == "tools");
            if !emits_tools {
                out.push(
                    Diagnostic::warning(
                        NOT_ENFORCED,
                        format!(
                            "subagent `{}` lists `tools`, but `{}` has no tool allowlist field, so the restriction is not enforced there",
                            agent.frontmatter.name, host.id
                        ),
                    )
                    .with_artifact(agent.frontmatter.name.clone())
                    .with_help("the subagent runs with this host's default tools; restrict it in the host's own permission settings if that matters"),
                );
            }
        }
    }
    out
}

fn has_tools(value: Option<&serde_yaml_ng::Value>) -> bool {
    value
        .and_then(serde_yaml_ng::Value::as_sequence)
        .is_some_and(|tools| !tools.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Agent, AgentMeta, Artifact, Meta, ProjectInfo, Targets};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn project(tools: &[&str], supported: &[&str]) -> Project {
        let agent = Agent {
            frontmatter: AgentMeta {
                name: "rev".into(),
                description: "d".into(),
                tools: tools.iter().map(|t| (*t).to_string()).collect(),
                model: None,
                readonly: None,
                is_background: None,
                targets: Targets {
                    supported: supported.iter().map(|s| (*s).to_string()).collect(),
                    overrides: BTreeMap::new(),
                },
            },
            body: "b".into(),
            source_path: PathBuf::from("x.md"),
        };
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: Targets::default(),
                parameters: BTreeMap::new(),
                settings: None,
                mcp_servers: BTreeMap::new(),
                ignore: Vec::new(),
                plugin: None,
            },
            artifacts: vec![Artifact::from_agent(agent)],
            root: PathBuf::from("."),
        }
    }

    fn hosts_warned(p: &Project) -> Vec<String> {
        check(p)
            .iter()
            .map(|d| {
                assert_eq!(d.code, NOT_ENFORCED);
                d.message.split('`').nth(5).unwrap_or_default().to_string()
            })
            .collect()
    }

    #[test]
    fn warns_where_the_subagent_field_map_drops_tools() {
        let p = project(&["Read"], &["claude-code", "opencode", "cursor", "codex"]);
        assert_eq!(hosts_warned(&p), vec!["cursor", "opencode", "codex"]);
    }

    #[test]
    fn silent_without_tools() {
        assert!(check(&project(&[], &["opencode"])).is_empty());
    }

    #[test]
    fn silent_where_the_subagent_is_dropped() {
        // agents-md has no subagent cell; the `dropped` lint covers it.
        assert!(check(&project(&["Read"], &["agents-md"])).is_empty());
    }
}
