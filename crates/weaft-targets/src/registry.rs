//! The host list: every backend, in the order of [`weaft_hosts::capability::all`].

use crate::target::Target;
use crate::{agents_md, antigravity, claude_code, codex, cursor, opencode, pi};
use weaft_hosts::capability::{self, HostCapabilities};

static CLAUDE_CODE: claude_code::ClaudeCode = claude_code::ClaudeCode;
static CURSOR: cursor::Cursor = cursor::Cursor;
static AGENTS_MD: agents_md::AgentsMd = agents_md::AgentsMd;
static OPENCODE: opencode::Opencode = opencode::Opencode;
static CODEX: codex::Codex = codex::Codex;
static ANTIGRAVITY: antigravity::Antigravity = antigravity::Antigravity;
static PI: pi::Pi = pi::Pi::new(false);
static PI_SUBAGENTS: pi::Pi = pi::Pi::new(true);

/// The single list of backends; lookup and display order both derive from it.
fn backends() -> [&'static dyn Target; 7] {
    [
        &CLAUDE_CODE,
        &CURSOR,
        &AGENTS_MD,
        &OPENCODE,
        &CODEX,
        &ANTIGRAVITY,
        &PI,
    ]
}

/// Resolve a target backend by its id.
pub fn target_by_id(id: &str) -> Option<&'static dyn Target> {
    backends().into_iter().find(|target| target.id() == id)
}

/// Resolve the backend for the project's effective capability view.
pub fn target_for_host(host: &HostCapabilities) -> Option<&'static dyn Target> {
    if host.id == capability::PI.id && host.supports_subagents {
        return Some(&PI_SUBAGENTS);
    }
    target_by_id(host.id)
}

/// All target backends, in display order — the same order as [`weaft_hosts::capability::all`]
/// (ADR-0003 parallel slices, joined by id).
pub fn all_targets() -> Vec<&'static dyn Target> {
    backends().to_vec()
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
