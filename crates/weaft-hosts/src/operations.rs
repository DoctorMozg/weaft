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
        "parallel" | "background" | "wait" | "send_message" | "cancel_agent"
            if !in_agent && matches!(host.id, "codex" | "antigravity") =>
        {
            Adapted
        },
        "send_message" => Unverified,
        "resume_agent" if !in_agent && host.id == "antigravity" => Adapted,
        "skill_path" | "skill_dir" if !in_agent => Adapted,
        "plugin_manifest" if host.package.and_then(|p| p.manifest_path).is_some() => Adapted,
        "instructions_path" | "skills_dir" | "memory_dir" | "rules_dir"
            if location(host.id, name, "project").is_some() =>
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
        "session_start" | "before_tool" | "after_tool" | "after_file_change" | "after_question"
        | "turn_end"
            if matches!(host.id, "claude-code" | "codex" | "antigravity") =>
        {
            Unverified
        },
        "session_end" | "before_prompt" | "before_compact" | "after_compact" | "agent_start"
        | "agent_stop"
            if matches!(host.id, "claude-code" | "codex") =>
        {
            Unverified
        },
        "session_start" | "session_end" | "before_prompt" | "before_tool" | "after_tool"
        | "after_file_change" | "after_question" | "before_compact" | "after_compact"
        | "agent_start" | "agent_stop" | "turn_end" => Unsupported,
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
        return if host.id == "claude-code" {
            Support::Native
        } else {
            Support::Unverified
        };
    }
    if host.id == "codex" {
        Support::Adapted
    } else if host.subagent_tool.is_some() {
        Support::Native
    } else {
        Support::Unverified
    }
}

/// Host configuration paths, distinct from the compiler's output layouts.
pub fn location(host: &str, name: &str, scope: &str) -> Option<&'static str> {
    match (host, name, scope) {
        ("claude-code", "plugin_root", "runtime") => Some("${CLAUDE_PLUGIN_ROOT}"),
        ("codex" | "antigravity", "plugin_root", "runtime") => Some("${PLUGIN_ROOT}"),
        ("claude-code", "skill_dir", "runtime") => Some("${CLAUDE_SKILL_DIR}"),
        ("codex" | "antigravity", "skill_dir", "runtime") => {
            Some("<directory containing this SKILL.md>")
        },
        ("claude-code", "instructions_path", "project") => Some("CLAUDE.md"),
        ("claude-code", "instructions_path", "user") => Some("~/.claude/CLAUDE.md"),
        ("codex" | "agents-md" | "opencode" | "antigravity", "instructions_path", "project") => {
            Some("AGENTS.md")
        },
        ("codex", "instructions_path", "user") => Some("~/.codex/AGENTS.md"),
        ("antigravity", "instructions_path", "user") => Some("~/.gemini/config/AGENTS.md"),
        ("claude-code", "rules_dir", "project") => Some(".claude/rules"),
        ("cursor", "rules_dir", "project") => Some(".cursor/rules"),
        ("antigravity", "rules_dir", "project") => Some(".agents/rules"),
        ("claude-code", "skills_dir", "project") => Some(".claude/skills"),
        ("codex" | "antigravity", "skills_dir", "project") => Some(".agents/skills"),
        ("claude-code", "memory_dir", "project") => Some(".claude/agent-memory"),
        _ => None,
    }
}

fn metadata_support(host: &HostCapabilities, name: &str, in_agent: bool) -> Support {
    let model_profile = in_agent
        && matches!(
            host.id,
            "claude-code" | "cursor" | "opencode" | "codex" | "antigravity"
        );
    match name {
        "model" if model_profile || (!in_agent && host.supports_per_skill_model) => Support::Native,
        "model_tier" if model_profile => Support::Adapted,
        "reasoning_effort" if in_agent && matches!(host.id, "claude-code" | "codex") => {
            Support::Native
        },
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
        "subagent" if host.id == "codex" => Some("spawn_agent"),
        "subagent" => host.subagent_tool,
        name => match (host.id, name) {
            ("claude-code", "delegate_worktree") => Some("Agent"),
            ("claude-code", "read_file") => Some("Read"),
            ("claude-code", "search_text") => Some("Grep"),
            ("claude-code", "edit_file") => Some("Edit"),
            ("claude-code", "shell") => Some("Bash"),
            ("claude-code", "web_search") => Some("WebSearch"),
            ("claude-code", "web_fetch") => Some("WebFetch"),
            ("claude-code", "send_message") => Some("SendMessage"),
            ("claude-code", "tool_search") => Some("ToolSearch"),
            ("claude-code", "task_create") => Some("TaskCreate"),
            ("opencode" | "pi", "read_file") => Some("read"),
            ("opencode", "search_text") => Some("grep"),
            ("opencode" | "pi", "edit_file") => Some("edit"),
            ("opencode", "shell") => Some("shell"),
            ("pi", "shell") => Some("bash"),
            ("opencode", "web_fetch") => Some("webfetch"),
            ("codex", "edit_file") => Some("apply_patch"),
            ("codex", "send_message") => Some("send_input"),
            ("antigravity", "read_file") => Some("read_file"),
            ("antigravity", "edit_file") => Some("edit_file"),
            ("antigravity", "shell") => Some("run_command"),
            ("antigravity", "web_search") => Some("search_web"),
            ("antigravity", "send_message") => Some("send_message"),
            ("antigravity", "task_create") => Some("update_steps"),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::{AGENTS_MD, ANTIGRAVITY, CLAUDE_CODE, CODEX, PI, PI_SUBAGENTS, all};
    use std::collections::BTreeSet;

    #[test]
    fn all_host_profiles_report_every_known_operation_in_both_contexts() {
        let unique: BTreeSet<_> = OPERATIONS.iter().collect();
        assert_eq!(unique.len(), OPERATIONS.len());
        for host in all() {
            for in_agent in [false, true] {
                for name in OPERATIONS {
                    assert!(
                        support(host, name, in_agent).is_some(),
                        "{name}: {}",
                        host.id
                    );
                }
                assert_eq!(support(host, "unknown_operation", in_agent), None);
            }
        }
    }

    #[test]
    fn questioning_tracks_context_and_never_confers_confirmation_enforcement() {
        assert_eq!(support(&CLAUDE_CODE, "ask", false), Some(Support::Native));
        assert_eq!(support(&CLAUDE_CODE, "ask", true), Some(Support::Prose));
        assert_eq!(
            support(&CLAUDE_CODE, "ask_many", false),
            Some(Support::Adapted)
        );
        assert_eq!(
            support(&CLAUDE_CODE, "confirm", false),
            Some(Support::Prose)
        );
        assert!(!Support::Prose.verified());
        assert!(!Support::Unverified.verified());
        assert!(!Support::Unsupported.verified());
        assert!(Support::Adapted.verified());
        assert!(Support::Native.verified());
    }

    #[test]
    fn delegation_honors_the_effective_profile() {
        assert_eq!(support(&PI, "delegate", false), Some(Support::Unsupported));
        assert_eq!(
            support(&PI_SUBAGENTS, "delegate", false),
            Some(Support::Native)
        );
        assert_eq!(tool_name(&PI_SUBAGENTS, "subagent"), Some("subagent"));
        assert_eq!(tool_name(&PI, "subagent"), None);
        assert_eq!(support(&CODEX, "delegate", false), Some(Support::Adapted));
        assert_eq!(support(&CODEX, "delegate", true), Some(Support::Unverified));
        assert_eq!(tool_name(&CODEX, "subagent"), Some("spawn_agent"));
    }

    #[test]
    fn hook_candidates_are_distinct_from_unsupported_events() {
        assert_eq!(
            support(&CODEX, "after_file_change", false),
            Some(Support::Unverified)
        );
        assert_eq!(
            support(&AGENTS_MD, "after_file_change", false),
            Some(Support::Unsupported)
        );
        assert_eq!(
            support(&ANTIGRAVITY, "session_end", false),
            Some(Support::Unsupported)
        );
    }

    #[test]
    fn metadata_support_tracks_the_kind_and_native_surface() {
        assert_eq!(support(&CODEX, "model_tier", true), Some(Support::Adapted));
        assert_eq!(
            support(&CODEX, "model_tier", false),
            Some(Support::Unsupported)
        );
        assert_eq!(
            support(&CODEX, "reasoning_effort", true),
            Some(Support::Native)
        );
        assert_eq!(
            support(&ANTIGRAVITY, "reasoning_effort", true),
            Some(Support::Unsupported)
        );
        assert_eq!(tool_name(&CODEX, "edit_file"), Some("apply_patch"));
        assert_eq!(tool_name(&ANTIGRAVITY, "shell"), Some("run_command"));
        assert_eq!(support(&CODEX, "ask_user", false), Some(Support::Prose));
        assert_eq!(tool_name(&CODEX, "ask_user"), None);
    }
}
