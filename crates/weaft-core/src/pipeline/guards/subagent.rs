//! Subagent guard-loss checks for `WLC019`.

use super::{GuardChecker, GuardSource, REMEDY_CLAUDE_PROJECT, REMEDY_EXCLUDE, REMEDY_INVALID};
use crate::pipeline::overrides::{AuthoredLeaf, OverrideView};
use crate::pipeline::resolve::Placement;
use weaft_hosts::capability::{
    CLAUDE_MEMORY_SCOPES, CLAUDE_MEMORY_TOOLS, CLAUDE_NON_WRITING_TOOLS, CLAUDE_PERMISSION_MODES,
    CLAUDE_WRITE_TOOLS,
};
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::Value;

struct SelectedTools {
    path: String,
    items: Vec<String>,
}

struct SubagentState {
    claude_agent: bool,
    pi_agent: bool,
    claude_memory: bool,
    tools: Option<SelectedTools>,
    authored_denials: Vec<String>,
}

pub(super) fn check_subagent_guards(checker: &mut GuardChecker<'_>) {
    let claude_agent = checker.is_claude_native(ArtifactKind::Subagent);
    let claude_project = claude_agent && checker.input.resolved.placement == Placement::Project;
    let pi_agent = checker.input.host.id == "pi"
        && checker.input.host.agent_supports_tools
        && checker.input.resolved.effective_kind == ArtifactKind::Subagent
        && !checker.input.resolved.is_reference_file();

    let authored_denials = checker.check_string_list_guard(
        ArtifactKind::Subagent,
        "disallowed_tools",
        Some("disallowedTools"),
        claude_agent,
    );
    let state = SubagentState {
        claude_agent,
        pi_agent,
        claude_memory: claude_agent && claude_memory_enabled(checker.input.view),
        tools: select_agent_tools(checker),
        authored_denials,
    };
    let readonly = check_agent_readonly(checker, &state);
    check_agent_tools(checker, &state, readonly);
    let hooks_remedy = if claude_agent {
        REMEDY_CLAUDE_PROJECT
    } else {
        REMEDY_EXCLUDE
    };
    checker.check_hooks_guard(ArtifactKind::Subagent, claude_project, hooks_remedy);
    check_permission_mode(checker, claude_project);
}

fn select_agent_tools(checker: &GuardChecker<'_>) -> Option<SelectedTools> {
    if checker.is_claude() {
        if let Some(value) = checker.input.view.get("tools") {
            let path = checker
                .input
                .view
                .leaf("tools")
                .map_or_else(|| "tools".to_owned(), |leaf| leaf.path.clone());
            return parse_tools_seq(value).map(|items| SelectedTools { path, items });
        }
    }
    let value = checker.input.artifact.frontmatter.fields.get("tools")?;
    if value.is_null() {
        return None;
    }
    parse_tools_seq(value).map(|items| SelectedTools {
        path: "tools".to_owned(),
        items,
    })
}

fn parse_tools_seq(value: &Value) -> Option<Vec<String>> {
    let seq = value.as_sequence()?;
    Some(
        seq.iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
    )
}

fn claude_memory_enabled(view: &OverrideView) -> bool {
    view.get("memory")
        .and_then(Value::as_str)
        .is_some_and(|scope| CLAUDE_MEMORY_SCOPES.items.contains(&scope))
}

fn check_agent_readonly(checker: &mut GuardChecker<'_>, state: &SubagentState) -> bool {
    let Some(value) = checker.input.artifact.frontmatter.fields.get("readonly") else {
        return false;
    };
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Bool(true) => {
            if checker.input.host.agent_supports_readonly || state.pi_agent {
                return true;
            }
            if state.claude_agent {
                if !claude_readonly_complete(state) {
                    checker.push(
                        "`claude-code` enforces `readonly` only by denying known write tools; surviving tools may still write or remain unknown".to_owned(),
                        "narrow `tools` to read-only tools or add `disallowedTools` for remaining tools",
                    );
                }
                return true;
            }
            let host = checker.host_id();
            checker.push(
                format!("`{host}` cannot enforce authored `readonly`"),
                REMEDY_EXCLUDE,
            );
            true
        },
        _ => {
            checker.push(
                "`readonly` has an invalid guard value: must be a Boolean".to_owned(),
                REMEDY_INVALID,
            );
            false
        },
    }
}

fn claude_readonly_complete(state: &SubagentState) -> bool {
    let Some(tools) = &state.tools else {
        return false;
    };
    if tools.items.is_empty() {
        return false;
    }
    let denials = effective_claude_denials(true, &state.authored_denials);
    let mut candidates: Vec<&str> = tools.items.iter().map(String::as_str).collect();
    if state.claude_memory {
        candidates.extend(CLAUDE_MEMORY_TOOLS.items);
    }
    candidates
        .into_iter()
        .filter(|tool| !is_denied(tool, &denials))
        .all(|tool| {
            CLAUDE_NON_WRITING_TOOLS
                .items
                .contains(&base_tool_name(tool))
        })
}

fn check_agent_tools(checker: &mut GuardChecker<'_>, state: &SubagentState, readonly: bool) {
    let Some(tools) = &state.tools else {
        return;
    };
    if state.pi_agent {
        return;
    }
    let path = &tools.path;
    if tools.items.is_empty() {
        let host = checker.host_id();
        checker.push(
            format!(
                "`{host}` has no verified enforcement for empty tool allowlist `{path}` (`[]`)"
            ),
            REMEDY_EXCLUDE,
        );
        return;
    }
    if state.claude_agent {
        check_claude_memory_tools(checker, state, tools, readonly);
        return;
    }
    let host = checker.host_id();
    checker.push(
        format!("`{host}` cannot enforce the authored tool allowlist `{path}`"),
        REMEDY_EXCLUDE,
    );
}

fn check_claude_memory_tools(
    checker: &mut GuardChecker<'_>,
    state: &SubagentState,
    tools: &SelectedTools,
    readonly: bool,
) {
    if !state.claude_memory {
        return;
    }
    let denials = effective_claude_denials(readonly, &state.authored_denials);
    let added: Vec<&str> = CLAUDE_MEMORY_TOOLS
        .items
        .iter()
        .copied()
        .filter(|tool| {
            !tools.items.iter().any(|allowed| allowed == tool) && !is_denied(tool, &denials)
        })
        .collect();
    if !added.is_empty() {
        checker.push(
            format!(
                "`claude-code` `memory` enables {} outside `{}`",
                added.join(", "),
                tools.path
            ),
            "deny the added memory tools via `disallowed_tools` or allow them explicitly",
        );
    }
}

fn check_permission_mode(checker: &mut GuardChecker<'_>, claude_project: bool) {
    let remedy = if checker.is_claude() {
        REMEDY_CLAUDE_PROJECT
    } else {
        REMEDY_EXCLUDE
    };
    if let Some(leaf) = checker.unread_claude_alias("permission_mode", "permissionMode") {
        report_unread_permission_mode(checker, leaf, remedy);
    }
    match checker.select_claude_or_top(ArtifactKind::Subagent, "permission_mode") {
        GuardSource::Absent => {},
        GuardSource::Invalid { path, reason } => {
            checker.push(format!("`{path}`: {reason}"), REMEDY_INVALID);
        },
        GuardSource::Value { path, value } => {
            check_permission_mode_value(checker, &path, value, claude_project, remedy);
        },
    }
}

fn report_unread_permission_mode(
    checker: &mut GuardChecker<'_>,
    leaf: &AuthoredLeaf,
    remedy: &'static str,
) {
    let path = &leaf.path;
    match leaf.value.as_str() {
        Some("plan" | "dontAsk") => {
            let host = checker.host_id();
            checker.push(
                format!(
                    "`{host}` does not read `{path}`, so the permission mode guard is not enforced"
                ),
                remedy,
            );
        },
        Some(mode) if CLAUDE_PERMISSION_MODES.items.contains(&mode) => {},
        _ => checker.push(
            format!("`{path}` has an invalid `permissionMode` value"),
            REMEDY_INVALID,
        ),
    }
}

fn check_permission_mode_value(
    checker: &mut GuardChecker<'_>,
    path: &str,
    value: &Value,
    claude_project: bool,
    remedy: &'static str,
) {
    match value.as_str() {
        Some(mode @ ("plan" | "dontAsk")) => {
            if !claude_project {
                let msg = if checker.is_claude()
                    && checker.input.resolved.placement == Placement::Package
                {
                    format!("`claude-code` plugin subagents ignore `{path}` (`{mode}`)")
                } else {
                    format!(
                        "`{}` cannot enforce authored `{path}` (`{mode}`)",
                        checker.host_id()
                    )
                };
                checker.push(msg, remedy);
            }
        },
        Some(mode) if CLAUDE_PERMISSION_MODES.items.contains(&mode) => {},
        _ => checker.push(
            format!("`{path}` has an invalid `permissionMode` value"),
            REMEDY_INVALID,
        ),
    }
}

fn effective_claude_denials(readonly: bool, authored: &[String]) -> Vec<&str> {
    let mut denials: Vec<&str> = Vec::new();
    if readonly {
        denials.extend(CLAUDE_WRITE_TOOLS.items);
    }
    denials.extend(authored.iter().map(String::as_str));
    denials
}

fn base_tool_name(tool: &str) -> &str {
    tool.split('(').next().unwrap_or(tool).trim()
}

fn is_denied(tool: &str, denials: &[&str]) -> bool {
    let base = base_tool_name(tool);
    denials.iter().any(|denied| {
        *denied == "*" || *denied == tool || (!denied.contains('(') && *denied == base)
    })
}
