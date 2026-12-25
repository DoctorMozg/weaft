use super::*;
use crate::hooks::tests::{event_names, rule, set, transitions};

#[test]
fn antigravity_events_grouping_and_matchers() {
    let d = &ANTIGRAVITY_HOOKS;
    assert!(!d.native_source);
    assert_eq!(d.events.len(), 6);
    assert_eq!(
        event_names(d),
        set([
            "SessionStart",
            "Stop",
            "PreInvocation",
            "PostInvocation",
            "PreToolUse",
            "PostToolUse",
        ])
    );
    for (name, identity) in [
        ("SessionStart", true),
        ("Stop", true),
        ("PreInvocation", false),
        ("PostInvocation", false),
    ] {
        let r = rule(d, name);
        assert_eq!(r.identity, identity, "{name} identity");
        assert_eq!(r.grouping, HookGrouping::Flat, "{name} grouping");
        assert_eq!(r.matcher, MatcherDomain::Unscoped, "{name} matcher");
    }
    for name in ["PreToolUse", "PostToolUse"] {
        let r = rule(d, name);
        assert!(r.identity, "{name} identity");
        assert_eq!(r.grouping, HookGrouping::Grouped);
        assert_eq!(
            r.matcher,
            MatcherDomain::Tools(&[
                "run_command",
                "read_file",
                "write_file",
                "edit_file",
                "ask_question",
                "search_web",
            ])
        );
    }
    for r in d.events {
        assert_eq!(r.timeout, HookTimeout::Seconds(30), "{} timeout", r.name);
    }
}

#[test]
fn antigravity_transitions_carry_evidence_and_stop_hint() {
    let d = &ANTIGRAVITY_HOOKS;
    assert_eq!(
        transitions(d),
        [
            (false, "PostToolUse", "PreInvocation"),
            (true, "UserPromptSubmit", "PreInvocation"),
            (false, "UserPromptSubmit", "PreInvocation"),
            (true, "SessionEnd", "Stop"),
            (false, "SessionEnd", "Stop"),
        ]
        .into_iter()
        .collect()
    );
    for t in d.transitions {
        assert!(
            !t.evidence.trim().is_empty(),
            "{:?} {}->{} needs evidence",
            t.action,
            t.from,
            t.to
        );
    }
    for action in [TransitionAction::Move, TransitionAction::Replace] {
        let stop = d
            .transition(action, "SessionEnd", "Stop")
            .expect("SessionEnd->Stop eligible");
        let hint = stop.hint.expect("Stop transition carries a hint");
        assert!(hint.contains("unverified"), "hint: {hint}");
    }
    assert!(
        d.transition(TransitionAction::Move, "PostToolUse", "PreInvocation")
            .is_none()
    );
    assert!(
        d.transition(TransitionAction::Replace, "SessionStart", "Stop")
            .is_none()
    );
}
