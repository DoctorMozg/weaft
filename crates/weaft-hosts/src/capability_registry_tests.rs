//! Single-source host registry + the `init_default` data flag.
//!
//! These tests pin the registry surface: the
//! `init_default: bool` field on every [`HostCapabilities`] const (true for the two hosts the
//! CLI `init` scaffolds by default — claude-code + cursor — false otherwise), and the two
//! registry-derived helpers `known_ids()` / `init_default_ids()` that replace the hardcoded id
//! literals in `diag.rs` and `lint/targets.rs`.
//!
//! `known_ids` lists all registered hosts. Antigravity and Pi are outside the init defaults.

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
