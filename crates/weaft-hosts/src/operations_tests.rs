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

/// Lists of operation names compile with a typo or a missing entry, unlike the slot types.
#[test]
fn listed_operation_names_are_known_unique_and_in_their_own_group() {
    let agent_calls = [
        "parallel",
        "background",
        "wait",
        "send_message",
        "resume_agent",
        "cancel_agent",
    ];
    let events = [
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
    let labels = ["ask_user", "tool_search"];
    for host in all().iter().copied().chain([&PI_SUBAGENTS]) {
        let profile = &host.operations;
        let labeled: Vec<_> = profile.tool_labels.iter().map(|(name, _)| *name).collect();
        for (list, group) in [
            (profile.adapted_agent_calls, &agent_calls[..]),
            (profile.unverified_events, &events[..]),
            (&labeled, &labels[..]),
        ] {
            let unique: BTreeSet<_> = list.iter().collect();
            assert_eq!(unique.len(), list.len(), "{}: {list:?}", host.id);
            for name in list {
                assert!(
                    group.contains(name) && OPERATIONS.contains(name),
                    "{}: {name}",
                    host.id
                );
            }
        }
    }
}
