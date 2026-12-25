//! Host-wide feature enums that `HostCapabilities` fields draw from.

use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PermissionModel {
    /// Host requires the LLM to ask the user before destructive ops.
    Explicit,
    /// Host gates ops itself via an approval UI.
    Implicit,
    /// Host runs everything sandboxed; no asking needed.
    Sandboxed,
}

/// How a host can ask the user a *structured* clarifying question (distinct from the
/// destructive-op gating captured by [`PermissionModel`]).
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AskUserSupport {
    /// Dedicated, blocking multiple-choice question tool (Claude `AskUserQuestion`,
    /// opencode `question`).
    Structured,
    /// Non-blocking questions with no documented schema (Cursor 2.4): the agent keeps working.
    NonBlocking,
    /// No author-declarable question primitive; rendered guidance falls back to prose.
    None,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SkillLayout {
    /// `.claude/skills/<name>/SKILL.md` + assets.
    ClaudeStyle,
    /// `.cursor/rules/<name>.mdc`.
    CursorMdc,
    /// `AGENTS.md` at project root.
    AgentsMd,
    /// `.opencode/skills/<name>/SKILL.md`.
    OpencodeSkill,
    /// Shared `.agents/skills/<name>/SKILL.md` layout.
    CodexSkill,
    /// `.pi/skills/<name>/SKILL.md`.
    PiSkill,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentLayout {
    /// `.claude/agents/<name>.md`.
    ClaudeAgents,
    /// `.cursor/agents/<name>.md`.
    CursorAgents,
    /// `.opencode/agent/<name>.md` (markdown + YAML frontmatter).
    OpencodeAgents,
    /// `.codex/agents/<name>.toml` (TOML document, not markdown).
    CodexAgents,
    /// `.agents/agents/<name>.md`.
    AntigravityAgents,
    /// `.pi/agents/<name>.md` with pi-subagents enabled.
    PiAgents,
    /// Host has no subagent concept.
    None,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FrontmatterDialect {
    /// `---\n...\n---`
    YamlDashes,
    /// No frontmatter block.
    None,
    /// TOML document (Codex subagent files).
    Toml,
}
