//! Claude Code hook dialect: the source dialect, every documented event passes through.

use super::{HookDialect, HookEnvelope, HookEventRule, HookTimeout, MatcherDomain, grouped};

const CLAUDE_DEFAULT: HookTimeout = HookTimeout::Seconds(600);
const CLAUDE_SHORT: HookTimeout = HookTimeout::Seconds(30);
const CLAUDE_NATIVE: MatcherDomain = MatcherDomain::Native;

const CLAUDE_EVENTS: &[HookEventRule] = &[
    grouped("PreToolUse", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PostToolUse", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PostToolUseFailure", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PermissionRequest", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PermissionDenied", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("SessionStart", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("Setup", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("SessionEnd", CLAUDE_NATIVE, HookTimeout::Constrained),
    grouped("Notification", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("SubagentStart", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("SubagentStop", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PreCompact", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PostCompact", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PreModelSwitch", CLAUDE_NATIVE, CLAUDE_SHORT),
    grouped("PostModelSwitch", CLAUDE_NATIVE, CLAUDE_SHORT),
    grouped("ConfigChange", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("DirectoryAdded", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("FileChanged", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("StopFailure", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("Interrupt", CLAUDE_NATIVE, CLAUDE_SHORT),
    grouped("InstructionsLoaded", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("UserPromptExpansion", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PreSkillShellCommand", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("Elicitation", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("ElicitationResult", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("CwdChanged", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("UserPromptSubmit", CLAUDE_NATIVE, CLAUDE_SHORT),
    grouped("PostToolBatch", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("Stop", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("TeammateIdle", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("TaskCreated", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("TaskCompleted", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("WorktreeCreate", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("WorktreeRemove", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("MessageDisplay", CLAUDE_NATIVE, HookTimeout::Seconds(10)),
];

const CLAUDE_COMMAND_KEYS: &[&str] = &[
    "type",
    "if",
    "timeout",
    "statusMessage",
    "once",
    "command",
    "args",
    "shell",
    "async",
    "asyncRewake",
    "onFailure",
];
const CLAUDE_HTTP_KEYS: &[&str] = &[
    "type",
    "if",
    "timeout",
    "statusMessage",
    "once",
    "url",
    "headers",
    "allowedEnvVars",
    "onFailure",
];
const CLAUDE_MCP_TOOL_KEYS: &[&str] = &[
    "type",
    "if",
    "timeout",
    "statusMessage",
    "once",
    "server",
    "tool",
    "input",
    "onFailure",
];
const CLAUDE_PROMPT_KEYS: &[&str] = &[
    "type",
    "if",
    "timeout",
    "statusMessage",
    "once",
    "prompt",
    "model",
];

/// Claude Code's documented handler keys for one handler `type` (None for an unknown type).
#[must_use]
pub fn claude_handler_keys(handler_type: &str) -> Option<&'static [&'static str]> {
    match handler_type {
        "command" => Some(CLAUDE_COMMAND_KEYS),
        "http" => Some(CLAUDE_HTTP_KEYS),
        "mcp_tool" => Some(CLAUDE_MCP_TOOL_KEYS),
        "prompt" | "agent" => Some(CLAUDE_PROMPT_KEYS),
        _ => None,
    }
}

/// Claude Code: the source dialect. Every documented event passes through by identity.
pub const CLAUDE_CODE_HOOKS: HookDialect = HookDialect {
    native_source: true,
    events: CLAUDE_EVENTS,
    matcher_map: &[],
    handler_types: &[],
    handler_fields: &[],
    default_handler_type: None,
    command_root: &[],
    envelope: HookEnvelope::HooksWrapper,
    transitions: &[],
};

#[cfg(test)]
#[path = "claude_code_tests.rs"]
mod tests;
