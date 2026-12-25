//! Registry lookups and the ids derived from `all()`.

use super::*;

#[test]
fn by_id_roundtrips_every_host() {
    for host in all() {
        assert_eq!(by_id(host.id).map(|h| h.id), Some(host.id));
    }
}

#[test]
fn unknown_id_is_none() {
    assert!(by_id("gemini").is_none());
}

#[test]
fn init_default_ids_are_claude_and_cursor_in_declared_order() {
    // The CLI `init` reads this instead of a hardcoded `vec!["claude-code","cursor"]`.
    // Order is the registry declaration order (`all()`), so the assertion is exact, not a set.
    assert_eq!(
        init_default_ids(),
        ["claude-code", "cursor"],
        "init_default_ids() must be exactly [claude-code, cursor] in declared order",
    );
}

#[test]
fn known_ids_contains_the_seven_current_hosts() {
    // The registry-derived id list that backs the `UnknownTarget` help and lint help strings.
    assert_eq!(
        known_ids(),
        [
            "claude-code",
            "cursor",
            "agents-md",
            "opencode",
            "codex",
            "antigravity",
            "pi"
        ]
    );
}
