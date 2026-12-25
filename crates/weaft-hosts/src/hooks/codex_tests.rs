use super::*;
use crate::hooks::HookGrouping;
use crate::hooks::tests::{event_names, rule, set, transitions};

const CODEX_EVENTS: [&str; 14] = [
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "PreCompact",
    "PostCompact",
    "SessionStart",
    "UserPromptSubmit",
    "Stop",
    "Interrupt",
    "PreModelRequest",
    "PostModelRequest",
    "SessionEnd",
    "SubagentStart",
    "SubagentStop",
];

#[test]
fn codex_events_matchers_and_timeouts() {
    let d = &CODEX_HOOKS;
    assert!(!d.native_source);
    assert_eq!(d.events.len(), 14);
    assert_eq!(event_names(d), set(CODEX_EVENTS));
    for name in CODEX_EVENTS {
        let r = rule(d, name);
        assert!(r.identity, "{name} identity");
        assert_eq!(r.grouping, HookGrouping::Grouped, "{name} grouping");
        let expected_timeout = if matches!(name, "SessionEnd" | "Interrupt") {
            HookTimeout::Constrained
        } else {
            HookTimeout::Seconds(600)
        };
        assert_eq!(r.timeout, expected_timeout, "{name} timeout");
    }
    for name in ["PreToolUse", "PostToolUse", "PermissionRequest"] {
        assert_eq!(
            rule(d, name).matcher,
            MatcherDomain::Tools(&["Bash", "apply_patch"]),
            "{name}"
        );
    }
    for name in ["PreCompact", "PostCompact"] {
        assert_eq!(
            rule(d, name).matcher,
            MatcherDomain::Values(&["manual", "auto"])
        );
    }
    assert_eq!(
        rule(d, "SessionStart").matcher,
        MatcherDomain::Values(&["startup", "resume", "clear", "compact", "fork"])
    );
    for name in [
        "UserPromptSubmit",
        "Stop",
        "Interrupt",
        "PreModelRequest",
        "PostModelRequest",
        "SessionEnd",
        "SubagentStart",
        "SubagentStop",
    ] {
        assert_eq!(rule(d, name).matcher, MatcherDomain::Unscoped, "{name}");
    }
}

#[test]
fn codex_transitions_are_two_replacements_including_same_event() {
    let d = &CODEX_HOOKS;
    assert_eq!(
        transitions(d),
        [
            (false, "PostToolUse", "UserPromptSubmit"),
            (false, "PostToolUse", "PostToolUse"),
        ]
        .into_iter()
        .collect()
    );
    let same = d
        .transition(TransitionAction::Replace, "PostToolUse", "PostToolUse")
        .expect("same-event Codex replacement is eligible");
    assert_eq!(same.action, TransitionAction::Replace);
    assert_eq!((same.from, same.to), ("PostToolUse", "PostToolUse"));
    assert!(
        d.transition(TransitionAction::Move, "PostToolUse", "UserPromptSubmit")
            .is_none(),
        "a replacement pair must not admit a plain move"
    );
    assert!(
        d.transition(TransitionAction::Replace, "UserPromptSubmit", "PostToolUse")
            .is_none(),
        "pairs are directional"
    );
}
