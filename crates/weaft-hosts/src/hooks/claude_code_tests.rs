use super::*;
use crate::hooks::HookGrouping;
use crate::hooks::tests::{event_names, rule, set};
use std::collections::BTreeSet;

const CLAUDE_EVENTS: [&str; 35] = [
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "PermissionDenied",
    "SessionStart",
    "Setup",
    "SessionEnd",
    "Notification",
    "SubagentStart",
    "SubagentStop",
    "PreCompact",
    "PostCompact",
    "PreModelSwitch",
    "PostModelSwitch",
    "ConfigChange",
    "DirectoryAdded",
    "FileChanged",
    "StopFailure",
    "Interrupt",
    "InstructionsLoaded",
    "UserPromptExpansion",
    "PreSkillShellCommand",
    "Elicitation",
    "ElicitationResult",
    "CwdChanged",
    "UserPromptSubmit",
    "PostToolBatch",
    "Stop",
    "TeammateIdle",
    "TaskCreated",
    "TaskCompleted",
    "WorktreeCreate",
    "WorktreeRemove",
    "MessageDisplay",
];

#[test]
fn claude_events_are_identity_grouped_with_native_matchers() {
    let d = &CLAUDE_CODE_HOOKS;
    assert!(d.native_source);
    assert_eq!(d.events.len(), CLAUDE_EVENTS.len());
    assert_eq!(event_names(d), set(CLAUDE_EVENTS));
    for name in CLAUDE_EVENTS {
        let r = rule(d, name);
        assert_eq!(r.name, name);
        assert!(r.identity, "{name} identity");
        assert_eq!(r.grouping, HookGrouping::Grouped, "{name} grouping");
        assert_eq!(r.matcher, MatcherDomain::Native, "{name} matcher");
    }
}

#[test]
fn claude_default_timeouts_follow_documented_event_overrides() {
    let d = &CLAUDE_CODE_HOOKS;
    for name in [
        "UserPromptSubmit",
        "Interrupt",
        "PreModelSwitch",
        "PostModelSwitch",
    ] {
        assert_eq!(rule(d, name).timeout, HookTimeout::Seconds(30), "{name}");
    }
    assert_eq!(rule(d, "MessageDisplay").timeout, HookTimeout::Seconds(10));
    assert_eq!(rule(d, "SessionEnd").timeout, HookTimeout::Constrained);
    for name in ["PreToolUse", "PostToolUse", "SessionStart", "Stop", "Setup"] {
        assert_eq!(rule(d, name).timeout, HookTimeout::Seconds(600), "{name}");
    }
}

#[test]
fn claude_handler_keys_follow_documented_type_tables() {
    let common = ["type", "if", "timeout", "statusMessage", "once"];
    let expect =
        |extra: &[&'static str]| common.iter().chain(extra).copied().collect::<BTreeSet<_>>();
    let keys = |t: &str| {
        claude_handler_keys(t)
            .unwrap_or_else(|| panic!("{t} is a Claude handler type"))
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        keys("command"),
        expect(&[
            "command",
            "args",
            "shell",
            "async",
            "asyncRewake",
            "onFailure"
        ])
    );
    assert_eq!(
        keys("http"),
        expect(&["url", "headers", "allowedEnvVars", "onFailure"])
    );
    assert_eq!(
        keys("mcp_tool"),
        expect(&["server", "tool", "input", "onFailure"])
    );
    assert_eq!(keys("prompt"), expect(&["prompt", "model"]));
    assert_eq!(keys("agent"), expect(&["prompt", "model"]));
    assert_eq!(claude_handler_keys("webhook"), None);
    assert_eq!(claude_handler_keys(""), None);
}
