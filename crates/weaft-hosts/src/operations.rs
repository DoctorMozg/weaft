//! Portable operation contracts for the host profile used during compilation.

use crate::capability::{AskUserSupport, HostCapabilities};
use crate::kind::ArtifactKind;

/// How a host profile can represent an operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Support {
    Native,
    Adapted,
    Prose,
    Unsupported,
    Unverified,
}

impl Support {
    /// Whether this profile has a native or equivalent adapted contract.
    pub fn verified(self) -> bool {
        matches!(self, Self::Native | Self::Adapted)
    }

    /// Stable name used in operation reports and diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Adapted => "adapted",
            Self::Prose => "prose",
            Self::Unsupported => "unsupported",
            Self::Unverified => "unverified",
        }
    }
}

/// Canonical operation names in report order.
pub const OPERATIONS: &[&str] = &[
    "ask",
    "choose",
    "ask_many",
    "notify",
    "confirm",
    "delegate",
    "delegate_worktree",
    "parallel",
    "background",
    "launch_mode",
    "wait",
    "handoff",
    "send_message",
    "resume_agent",
    "cancel_agent",
    "invoke_skill",
    "invoke_command",
    "read_asset",
    "read_companion",
    "run_script",
    "asset_path",
    "skill_path",
    "plugin_root",
    "skill_dir",
    "arguments",
    "instructions_path",
    "rules_dir",
    "skills_dir",
    "memory_dir",
    "plugin_manifest",
    "plan",
    "task_create",
    "task_start",
    "task_update",
    "task_get",
    "task_list",
    "task_stop",
    "task_done",
    "task_blocked",
    "enter_plan_mode",
    "approve_plan",
    "tool",
    "read_file",
    "search_text",
    "edit_file",
    "shell",
    "web_search",
    "web_fetch",
    "ask_user",
    "tool_label",
    "tool_search",
    "subagent",
    "discover_tool",
    "mcp_tool",
    "require_mcp",
    "run",
    "readonly",
    "require_approval",
    "restrict_tools",
    "require_tool",
    "model",
    "model_tier",
    "reasoning_effort",
    "checkpoint",
    "save_context",
    "restore_context",
    "summarize_context",
    "remember",
    "session_start",
    "session_end",
    "before_prompt",
    "before_tool",
    "after_tool",
    "after_file_change",
    "after_question",
    "before_compact",
    "after_compact",
    "agent_start",
    "agent_stop",
    "turn_end",
];

/// Static support for a known operation in a top-level or subagent context.
pub fn support(host: &HostCapabilities, name: &str, in_agent: bool) -> Option<Support> {
    use Support::{Adapted, Native, Prose, Unsupported, Unverified};

    Some(match name {
        "ask" | "ask_user" => ask_support(host, in_agent),
        "choose" | "ask_many" => match ask_support(host, in_agent) {
            Native => Adapted,
            support => support,
        },
        "delegate" | "subagent" | "delegate_worktree" => delegation_support(host, name, in_agent),
        "parallel" | "background" | "wait" | "send_message" | "resume_agent" | "cancel_agent"
            if !host.supports_subagents =>
        {
            Unsupported
        },
        "parallel" | "background" | "wait" | "send_message" | "resume_agent" | "cancel_agent"
            if !in_agent && host.operations.adapted_agent_calls.contains(&name) =>
        {
            Adapted
        },
        "send_message" => Unverified,
        "skill_path" | "skill_dir" if !in_agent => Adapted,
        "plugin_manifest" if host.package.and_then(|p| p.manifest_path).is_some() => Adapted,
        "instructions_path" | "skills_dir" | "memory_dir" | "rules_dir"
            if location(host, name, "project").is_some() =>
        {
            Adapted
        },
        "invoke_skill" if host.supports_slash_commands => Native,
        "asset_path" | "read_asset" | "read_companion" => {
            bundled_file_support(host, name, in_agent)
        },
        "mcp_tool" | "require_mcp" if !host.supports_mcp => Unsupported,
        "readonly" if in_agent && host.agent_supports_readonly => Native,
        "restrict_tools" if in_agent && host.agent_supports_tools => Native,
        "model" | "model_tier" | "reasoning_effort" => metadata_support(host, name, in_agent),
        "session_start" | "session_end" | "before_prompt" | "before_tool" | "after_tool"
        | "after_file_change" | "after_question" | "before_compact" | "after_compact"
        | "agent_start" | "agent_stop" | "turn_end" => {
            if host.operations.unverified_events.contains(&name) {
                Unverified
            } else {
                Unsupported
            }
        },
        "launch_mode" | "tool_label" | "notify" | "confirm" | "handoff" | "plan"
        | "task_create" | "task_start" | "task_update" | "task_get" | "task_list" | "task_stop"
        | "task_done" | "task_blocked" | "enter_plan_mode" | "approve_plan"
        | "require_approval" | "checkpoint" | "save_context" | "restore_context"
        | "summarize_context" | "remember" | "invoke_skill" | "invoke_command" | "readonly"
        | "restrict_tools" => Prose,
        name if tool_name(host, name).is_some() => Native,
        name if OPERATIONS.contains(&name) => Unverified,
        _ => return None,
    })
}

/// Reads of files that ship with a skill. `read_companion` is described for a directory skill in a
/// project, where it copies the text on hosts that don't ship the file.
fn bundled_file_support(host: &HostCapabilities, operation: &str, in_agent: bool) -> Support {
    let skill = host.kinds.get(ArtifactKind::Skill).layout;
    match operation {
        "read_companion" if in_agent => Support::Unsupported,
        "read_companion" if !(host.supports_assets && skill.has_skill_directory()) => {
            Support::Prose
        },
        _ if host.supports_assets => Support::Adapted,
        _ => Support::Unsupported,
    }
}

fn delegation_support(host: &HostCapabilities, operation: &str, in_agent: bool) -> Support {
    if !host.supports_subagents {
        return Support::Unsupported;
    }
    if in_agent {
        return Support::Unverified;
    }
    if operation == "delegate_worktree" {
        return if host.operations.tools.delegate_worktree.is_some() {
            Support::Native
        } else {
            Support::Unverified
        };
    }
    if host.operations.tools.spawn_agent.is_some() {
        Support::Adapted
    } else if host.subagent_tool.is_some() {
        Support::Native
    } else {
        Support::Unverified
    }
}

/// Host configuration paths, distinct from the compiler's output layouts.
pub fn location(host: &HostCapabilities, name: &str, scope: &str) -> Option<&'static str> {
    host.operations.locations.get(name, scope)
}

fn metadata_support(host: &HostCapabilities, name: &str, in_agent: bool) -> Support {
    let models = host.models.filter(|_| in_agent);
    match name {
        "model" if models.is_some() || (!in_agent && host.supports_per_skill_model) => {
            Support::Native
        },
        "model_tier" if models.is_some() => Support::Adapted,
        "reasoning_effort" if models.is_some_and(|rules| rules.effort.is_some()) => Support::Native,
        _ => Support::Unsupported,
    }
}

fn ask_support(host: &HostCapabilities, in_agent: bool) -> Support {
    if (!in_agent || host.ask_user_in_subagents)
        && host.ask_user_support == AskUserSupport::Structured
        && host.ask_user_primitive.is_some()
    {
        Support::Native
    } else {
        Support::Prose
    }
}

/// Resolve a canonical tool to its name on the host profile.
///
/// Check [support] separately for the current calling context.
pub fn tool_name(host: &HostCapabilities, name: &str) -> Option<&'static str> {
    match name {
        "ask_user" => host.ask_user_primitive,
        "subagent" => host.operations.tools.spawn_agent.or(host.subagent_tool),
        name => host.operations.tools.get(name),
    }
}

#[cfg(test)]
#[path = "operations_tests.rs"]
mod tests;
