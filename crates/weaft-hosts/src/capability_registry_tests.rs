//! Published host ids and the hosts that `weaft init` picks by default.

use super::*;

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
