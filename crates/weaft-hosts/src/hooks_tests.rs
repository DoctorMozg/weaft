use super::*;
use crate::capability;
use std::collections::BTreeSet;

pub(super) fn set<'a>(items: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
    items.into_iter().collect()
}

pub(super) fn rule(dialect: &HookDialect, name: &str) -> &'static HookEventRule {
    dialect
        .event(name)
        .unwrap_or_else(|| panic!("event {name} missing from dialect"))
}

pub(super) fn event_names(dialect: &HookDialect) -> BTreeSet<&'static str> {
    dialect.events.iter().map(|e| e.name).collect()
}

pub(super) fn transitions(dialect: &HookDialect) -> BTreeSet<(bool, &'static str, &'static str)> {
    dialect
        .transitions
        .iter()
        .map(|t| (t.action == TransitionAction::Move, t.from, t.to))
        .collect()
}

#[test]
fn event_lookup_misses_unknown_and_unregistered_events() {
    assert!(CLAUDE_CODE_HOOKS.event("NotAnEvent").is_none());
    assert!(CODEX_HOOKS.event("Notification").is_none());
    assert!(ANTIGRAVITY_HOOKS.event("UserPromptSubmit").is_none());
    assert!(ANTIGRAVITY_HOOKS.event("SessionEnd").is_none());
    // Lookup is exact: host event names are case-sensitive.
    assert!(CODEX_HOOKS.event("stop").is_none());
}

#[test]
fn hook_dialect_is_attached_only_to_hook_hosts() {
    let attached = |id: &str| {
        capability::by_id(id)
            .unwrap_or_else(|| panic!("missing host {id}"))
            .hook_dialect
    };
    assert_eq!(attached("claude-code"), Some(&CLAUDE_CODE_HOOKS));
    assert_eq!(attached("codex"), Some(&CODEX_HOOKS));
    assert_eq!(attached("antigravity"), Some(&ANTIGRAVITY_HOOKS));
    for id in ["cursor", "agents-md", "opencode", "pi"] {
        assert_eq!(attached(id), None, "{id}");
    }
    assert_eq!(capability::PI_SUBAGENTS.hook_dialect, None);
}

#[test]
fn template_context_does_not_expose_the_hook_dialect() {
    let json = serde_json::to_value(capability::by_id("codex").unwrap()).unwrap();
    assert!(json.get("hook_dialect").is_none());
}
