//! Codex hook dialect.

use super::{
    HookDialect, HookEnvelope, HookEventRule, HookTimeout, HookTransition, MatcherDomain,
    TransitionAction, grouped,
};

const CODEX_TOOLS: MatcherDomain = MatcherDomain::Tools(&["Bash", "apply_patch"]);
const CODEX_COMPACT: MatcherDomain = MatcherDomain::Values(&["manual", "auto"]);
const CODEX_DEFAULT: HookTimeout = HookTimeout::Seconds(600);

const CODEX_EVENTS: &[HookEventRule] = &[
    grouped("PreToolUse", CODEX_TOOLS, CODEX_DEFAULT),
    grouped("PostToolUse", CODEX_TOOLS, CODEX_DEFAULT),
    grouped("PermissionRequest", CODEX_TOOLS, CODEX_DEFAULT),
    grouped("PreCompact", CODEX_COMPACT, CODEX_DEFAULT),
    grouped("PostCompact", CODEX_COMPACT, CODEX_DEFAULT),
    grouped(
        "SessionStart",
        MatcherDomain::Values(&["startup", "resume", "clear", "compact", "fork"]),
        CODEX_DEFAULT,
    ),
    grouped("UserPromptSubmit", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped("Stop", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped(
        "Interrupt",
        MatcherDomain::Unscoped,
        HookTimeout::Constrained,
    ),
    grouped("PreModelRequest", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped("PostModelRequest", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped(
        "SessionEnd",
        MatcherDomain::Unscoped,
        HookTimeout::Constrained,
    ),
    grouped("SubagentStart", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped("SubagentStop", MatcherDomain::Unscoped, CODEX_DEFAULT),
];

/// `OpenAI` Codex plugin hooks (`hooks/hooks.json`, command handlers only).
pub const CODEX_HOOKS: HookDialect = HookDialect {
    native_source: false,
    events: CODEX_EVENTS,
    matcher_map: &[("Edit", "apply_patch"), ("Write", "apply_patch")],
    handler_types: &["command"],
    handler_fields: &["type", "command", "timeout", "statusMessage", "async"],
    default_handler_type: None,
    command_root: &[],
    envelope: HookEnvelope::HooksWrapper,
    transitions: &[
        HookTransition {
            action: TransitionAction::Replace,
            from: "PostToolUse",
            to: "UserPromptSubmit",
            evidence: "the packaged replacement script runs on Codex UserPromptSubmit with the \
                       pinned runtime and reads the prompt payload it needs",
            hint: None,
        },
        HookTransition {
            action: TransitionAction::Replace,
            from: "PostToolUse",
            to: "PostToolUse",
            evidence: "the packaged replacement script runs on Codex PostToolUse for the native \
                       tool matcher with the pinned runtime",
            hint: None,
        },
    ],
};

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
