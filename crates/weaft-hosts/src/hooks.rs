//! Hook dialect types (ADR-0027 D6, ADR-0028 D7); the per-host dialect data lives in submodules.
//! The translator in `weaft-targets` reads this data and selects nothing on its own.

mod antigravity;
mod claude_code;
mod codex;

pub use antigravity::ANTIGRAVITY_HOOKS;
pub use claude_code::{CLAUDE_CODE_HOOKS, claude_handler_keys};
pub use codex::CODEX_HOOKS;

/// One host's hook dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookDialect {
    /// `true` only for Claude Code: the source dialect. Events, matchers and handler keys
    /// pass through verbatim; only route keys are stripped and authored routes applied.
    pub native_source: bool,
    /// Receiving events. `identity: true` rows are reachable by name identity.
    pub events: &'static [HookEventRule],
    /// Source tool token -> host tool token (Codex `Edit`/`Write` -> `apply_patch`, ...).
    pub matcher_map: &'static [(&'static str, &'static str)],
    /// Handler `type` values kept on this host. Empty on the native dialect, which never reads it.
    pub handler_types: &'static [&'static str],
    /// Handler keys kept on this host (including `type`). Empty on the native dialect.
    pub handler_fields: &'static [&'static str],
    /// `type` assumed when a native replacement handler omits it (Antigravity: `Some("command")`).
    pub default_handler_type: Option<&'static str>,
    /// Leading plugin-root prefixes rewritten in commands (Antigravity -> `./`). Empty = none.
    pub command_root: &'static [(&'static str, &'static str)],
    pub envelope: HookEnvelope,
    /// Action-specific eligible source -> destination pairs (ADR-0028 determination 4).
    pub transitions: &'static [HookTransition],
}

impl HookDialect {
    /// The receiving event named exactly `name`, if this host has one.
    #[must_use]
    pub fn event(&self, name: &str) -> Option<&'static HookEventRule> {
        self.events.iter().find(|rule| rule.name == name)
    }

    /// The eligible `action` pair `from` -> `to`, if this host admits it.
    #[must_use]
    pub fn transition(
        &self,
        action: TransitionAction,
        from: &str,
        to: &str,
    ) -> Option<&'static HookTransition> {
        self.transitions
            .iter()
            .find(|t| t.action == action && t.from == from && t.to == to)
    }
}

/// One receiving event of a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookEventRule {
    pub name: &'static str,
    pub identity: bool,
    pub grouping: HookGrouping,
    pub matcher: MatcherDomain,
    pub timeout: HookTimeout,
}

/// Whether an event holds matcher groups or lists handlers directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookGrouping {
    Grouped,
    Flat,
}

/// What a group `matcher` may say on an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatcherDomain {
    /// Matchers pass through verbatim (Claude, the source dialect).
    Native,
    /// Tool-name matcher; scoped tokens must map through `matcher_map` or be one of these
    /// verified native tokens.
    Tools(&'static [&'static str]),
    /// Closed literal value set (Codex `SessionStart` sources, compact triggers).
    Values(&'static [&'static str]),
    /// Host ignores matchers: only an unscoped matcher is admitted.
    Unscoped,
}

/// An event's default command timeout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookTimeout {
    Seconds(u32),
    /// The host bounds the handler by something other than a fixed default (session teardown).
    Constrained,
}

/// The top-level shape of a host's hook file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEnvelope {
    /// `{"description"?, "hooks": {...}}`.
    HooksWrapper,
    /// `{"<plugin>": {...}}`.
    PluginGroup,
}

/// An authored route action that needs an eligible pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionAction {
    Move,
    Replace,
}

/// One eligible route pair with the runtime evidence it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookTransition {
    pub action: TransitionAction,
    pub from: &'static str,
    pub to: &'static str,
    /// Required runtime evidence recorded with eligibility.
    pub evidence: &'static str,
    pub hint: Option<&'static str>,
}

const fn grouped(
    name: &'static str,
    matcher: MatcherDomain,
    timeout: HookTimeout,
) -> HookEventRule {
    HookEventRule {
        name,
        identity: true,
        grouping: HookGrouping::Grouped,
        matcher,
        timeout,
    }
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;
