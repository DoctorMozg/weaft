//! Antigravity hook dialect.

use super::{
    HookDialect, HookEnvelope, HookEventRule, HookGrouping, HookTimeout, HookTransition,
    MatcherDomain, TransitionAction, grouped,
};

const ANTIGRAVITY_TIMEOUT: HookTimeout = HookTimeout::Seconds(30);
const ANTIGRAVITY_TOOLS: MatcherDomain = MatcherDomain::Tools(&[
    "run_command",
    "read_file",
    "write_file",
    "edit_file",
    "ask_question",
    "search_web",
]);

const fn flat(name: &'static str, identity: bool) -> HookEventRule {
    HookEventRule {
        name,
        identity,
        grouping: HookGrouping::Flat,
        matcher: MatcherDomain::Unscoped,
        timeout: ANTIGRAVITY_TIMEOUT,
    }
}

const ANTIGRAVITY_PROMPT_EVIDENCE: &str = "PreInvocation fires before every model call; the \
    packaged script must gate on the first call of each prompt and no-op on later calls";
const ANTIGRAVITY_STOP_EVIDENCE: &str =
    "the packaged script's effects are observed once per Antigravity Stop in the pinned runtime";
const ANTIGRAVITY_STOP_HINT: &str =
    "Antigravity Stop cadence is unverified: it may fire on every agent stop, not once per session";

/// Antigravity plugin-grouped hooks (command handlers, flat session events).
pub const ANTIGRAVITY_HOOKS: HookDialect = HookDialect {
    native_source: false,
    events: &[
        flat("SessionStart", true),
        flat("Stop", true),
        flat("PreInvocation", false),
        flat("PostInvocation", false),
        grouped("PreToolUse", ANTIGRAVITY_TOOLS, ANTIGRAVITY_TIMEOUT),
        grouped("PostToolUse", ANTIGRAVITY_TOOLS, ANTIGRAVITY_TIMEOUT),
    ],
    matcher_map: &[
        ("Write", "write_file"),
        ("Edit", "edit_file"),
        ("Bash", "run_command"),
        ("Read", "read_file"),
        ("AskUserQuestion", "ask_question"),
        ("WebSearch", "search_web"),
    ],
    handler_types: &["command"],
    handler_fields: &["type", "command", "timeout"],
    default_handler_type: Some("command"),
    command_root: &[
        ("\"${CLAUDE_PLUGIN_ROOT}\"/", "./"),
        ("${CLAUDE_PLUGIN_ROOT}/", "./"),
    ],
    envelope: HookEnvelope::PluginGroup,
    transitions: &[
        HookTransition {
            action: TransitionAction::Replace,
            from: "PostToolUse",
            to: "PreInvocation",
            evidence: ANTIGRAVITY_PROMPT_EVIDENCE,
            hint: None,
        },
        HookTransition {
            action: TransitionAction::Move,
            from: "UserPromptSubmit",
            to: "PreInvocation",
            evidence: ANTIGRAVITY_PROMPT_EVIDENCE,
            hint: None,
        },
        HookTransition {
            action: TransitionAction::Replace,
            from: "UserPromptSubmit",
            to: "PreInvocation",
            evidence: ANTIGRAVITY_PROMPT_EVIDENCE,
            hint: None,
        },
        HookTransition {
            action: TransitionAction::Move,
            from: "SessionEnd",
            to: "Stop",
            evidence: ANTIGRAVITY_STOP_EVIDENCE,
            hint: Some(ANTIGRAVITY_STOP_HINT),
        },
        HookTransition {
            action: TransitionAction::Replace,
            from: "SessionEnd",
            to: "Stop",
            evidence: ANTIGRAVITY_STOP_EVIDENCE,
            hint: Some(ANTIGRAVITY_STOP_HINT),
        },
    ],
};

#[cfg(test)]
#[path = "antigravity_tests.rs"]
mod tests;
