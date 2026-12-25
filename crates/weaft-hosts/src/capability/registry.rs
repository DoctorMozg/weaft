//! The host registry: `all()` is the one list, and every other lookup derives from it.

use super::{AGENTS_MD, ANTIGRAVITY, CLAUDE_CODE, CODEX, CURSOR, HostCapabilities, OPENCODE, PI};

/// Look up a host by its stable id.
pub fn by_id(id: &str) -> Option<&'static HostCapabilities> {
    all().iter().copied().find(|host| host.id == id)
}

/// All known hosts, in display order.
pub fn all() -> &'static [&'static HostCapabilities] {
    &[
        &CLAUDE_CODE,
        &CURSOR,
        &AGENTS_MD,
        &OPENCODE,
        &CODEX,
        &ANTIGRAVITY,
        &PI,
    ]
}

/// Every known host id, in registry order, for the `UnknownTarget` and lint help strings.
#[must_use]
pub fn known_ids() -> Vec<&'static str> {
    all().iter().map(|h| h.id).collect()
}

/// The host ids `weaft init` scaffolds by default, in registry order.
#[must_use]
pub fn init_default_ids() -> Vec<&'static str> {
    all()
        .iter()
        .filter(|h| h.init_default)
        .map(|h| h.id)
        .collect()
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
