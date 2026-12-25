//! The read-side layout table: which host reads which installed path, with its evidence.

use crate::file_kind::FileKind;

/// A host that also reads a layout whose primary host is different.
#[derive(Clone, Copy)]
pub struct Reader {
    pub host: &'static str,
    pub source: &'static str,
    pub checked_on: &'static str,
}

/// One read-side layout and the evidence for how hosts use it.
pub struct Entry {
    pub pattern: &'static str,
    pub kind: FileKind,
    pub primary: Option<&'static str>,
    pub readers: &'static [Reader],
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "retained as discovery provenance")
    )]
    pub source: &'static str,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "retained as discovery provenance")
    )]
    pub checked_on: &'static str,
}

const CLAUDE_SKILLS: &str = "https://code.claude.com/docs/en/skills";
const CLAUDE_AGENTS: &str = "https://code.claude.com/docs/en/sub-agents";
const CLAUDE_MEMORY: &str = "https://code.claude.com/docs/en/memory";
const CURSOR_RULES: &str = "https://docs.grok.com/build/agents-window/rules";
const CURSOR_AGENTS: &str = "https://docs.grok.com/build/agents-window/subagents";
const OPENCODE_RULES: &str = "https://opencode.ai/docs/rules/";
const OPENCODE_INSTRUCTIONS: &str = "https://opencode.ai/docs/instructions/#claudemd-fallback";
const OPENCODE_SKILLS: &str = "https://opencode.ai/docs/skills#discovery";
pub(super) const OPENCODE_AGENTS: &str = "https://opencode.ai/docs/migrate-v1/#agent-files";
const AGENT_SKILLS_SPEC: &str =
    "https://agentskills.io/client-implementation/adding-skills-support#where-to-scan";
const CODEX_AGENTS: &str = "https://learn.chatgpt.com/docs/agent-configuration/agents-md";
pub(crate) const ANTIGRAVITY_RULES: &str = "https://antigravity.google/docs/rules/";
pub(crate) const ANTIGRAVITY_AGENTS: &str = "https://antigravity.google/docs/subagents/";
pub(crate) const PI_AGENTS: &str =
    "https://github.com/nicobailon/pi-subagents/blob/v0.90.0/docs/agents.md";
const PI_CONTEXT: &str =
    "https://github.com/earendil-works/pi/blob/v1.7.0/packages/coding-agent/docs/configuration.md";
pub(crate) const PI_SKILLS: &str =
    "https://github.com/earendil-works/pi/blob/v1.7.0/packages/coding-agent/docs/skills.md";
pub(crate) const ANTIGRAVITY_SKILLS: &str = "https://antigravity.google/docs/skills/";
pub(super) const HOST_TARGETS_CHECKED_ON: &str = "2026-12-13";
const CHECKED_ON: &str = "2026-12-10";
const SHARED_SKILL_READERS_CHECKED_ON: &str = "2026-12-11";
pub(super) const OPENCODE_CHECKED_ON: &str = "2026-12-13";
const AGENT_SKILLS_CHECKED_ON: &str = "2026-12-13";

/// The boundary within which a host chooses between installed layouts.
pub enum PrecedenceScope {
    ProjectSubagents,
    DirectoryInstructions,
}

/// A documented order over discovered kinds for one host.
pub struct Precedence {
    pub host: &'static str,
    pub scope: PrecedenceScope,
    pub order: &'static [FileKind],
    pub source: &'static str,
    pub checked_on: &'static str,
}

pub const CURSOR_SUBAGENT_PRECEDENCE: Precedence = Precedence {
    host: "cursor",
    scope: PrecedenceScope::ProjectSubagents,
    order: &[FileKind::CursorAgent, FileKind::ClaudeSubagent],
    source: CURSOR_AGENTS,
    checked_on: CHECKED_ON,
};

pub const OPENCODE_INSTRUCTION_PRECEDENCE: Precedence = Precedence {
    host: "opencode",
    scope: PrecedenceScope::DirectoryInstructions,
    order: &[FileKind::AgentsMd, FileKind::ClaudeMemory],
    source: OPENCODE_INSTRUCTIONS,
    checked_on: "2026-12-12",
};

/// First kind wins within the scope, using the reader layouts in `TABLE`.
pub static PRECEDENCE: &[Precedence] =
    &[CURSOR_SUBAGENT_PRECEDENCE, OPENCODE_INSTRUCTION_PRECEDENCE];

const AGENTS_MD_READERS: &[Reader] = &[
    Reader {
        host: "claude-code",
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Reader {
        host: "codex",
        source: CODEX_AGENTS,
        checked_on: CHECKED_ON,
    },
    Reader {
        host: "cursor",
        source: CURSOR_RULES,
        checked_on: CHECKED_ON,
    },
    Reader {
        host: "opencode",
        source: OPENCODE_RULES,
        checked_on: CHECKED_ON,
    },
    Reader {
        host: "antigravity",
        source: ANTIGRAVITY_RULES,
        checked_on: HOST_TARGETS_CHECKED_ON,
    },
    Reader {
        host: "pi",
        source: PI_CONTEXT,
        checked_on: HOST_TARGETS_CHECKED_ON,
    },
];

const CLAUDE_FALLBACK_READERS: &[Reader] = &[Reader {
    host: OPENCODE_INSTRUCTION_PRECEDENCE.host,
    source: OPENCODE_INSTRUCTION_PRECEDENCE.source,
    checked_on: OPENCODE_INSTRUCTION_PRECEDENCE.checked_on,
}];

const SHARED_SKILL_READERS: &[Reader] = &[
    Reader {
        host: "codex",
        source: "https://learn.chatgpt.com/docs/build-skills#where-codex-loads-local-skills",
        checked_on: SHARED_SKILL_READERS_CHECKED_ON,
    },
    Reader {
        host: "cursor",
        // Project-level discovery is documented for Agents Window.
        source: "https://docs.grok.com/build/agents-window/skills#skill-directories",
        checked_on: SHARED_SKILL_READERS_CHECKED_ON,
    },
    Reader {
        host: "opencode",
        source: "https://opencode.ai/docs/skills#discovery",
        checked_on: SHARED_SKILL_READERS_CHECKED_ON,
    },
    Reader {
        host: "antigravity",
        source: ANTIGRAVITY_SKILLS,
        checked_on: HOST_TARGETS_CHECKED_ON,
    },
    Reader {
        host: "pi",
        source: PI_SKILLS,
        checked_on: HOST_TARGETS_CHECKED_ON,
    },
];

/// Specific memory layouts precede the generic filename suffix.
pub static TABLE: &[Entry] = &[
    Entry {
        pattern: ".claude/skills/*/SKILL.md",
        kind: FileKind::ClaudeSkill,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_SKILLS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".claude/agents/**/*.md",
        kind: FileKind::ClaudeSubagent,
        primary: Some("claude-code"),
        readers: &[Reader {
            host: "cursor",
            source: CURSOR_AGENTS,
            checked_on: CHECKED_ON,
        }],
        source: CLAUDE_AGENTS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".claude/commands/**/*.md",
        kind: FileKind::ClaudeCommand,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_SKILLS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".claude/rules/**/*.md",
        kind: FileKind::ClaudeRule,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".claude/CLAUDE.md",
        kind: FileKind::ClaudeMemory,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "*/**/CLAUDE.md",
        kind: FileKind::ClaudeMemory,
        primary: Some("claude-code"),
        readers: CLAUDE_FALLBACK_READERS,
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "CLAUDE.md",
        kind: FileKind::ClaudeMemory,
        primary: Some("claude-code"),
        readers: CLAUDE_FALLBACK_READERS,
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "CLAUDE.local.md",
        kind: FileKind::ClaudeMemory,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "AGENTS.md",
        kind: FileKind::AgentsMd,
        primary: Some("agents-md"),
        readers: AGENTS_MD_READERS,
        source: "https://agents.md/",
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "AGENTS.override.md",
        kind: FileKind::AgentsOverride,
        primary: Some("codex"),
        readers: &[],
        source: CODEX_AGENTS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".cursor/rules/**/*.mdc",
        kind: FileKind::CursorRule,
        primary: Some("cursor"),
        readers: &[],
        source: CURSOR_RULES,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".cursor/agents/*.md",
        kind: FileKind::CursorAgent,
        primary: Some("cursor"),
        readers: &[],
        source: CURSOR_AGENTS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".opencode/skills/*/SKILL.md",
        kind: FileKind::OpencodeSkill,
        primary: Some("opencode"),
        readers: &[],
        source: OPENCODE_SKILLS,
        checked_on: OPENCODE_CHECKED_ON,
    },
    Entry {
        pattern: ".opencode/agent/*.md",
        kind: FileKind::OpencodeAgent,
        primary: Some("opencode"),
        readers: &[],
        source: OPENCODE_AGENTS,
        checked_on: OPENCODE_CHECKED_ON,
    },
    Entry {
        pattern: ".agents/skills/*/SKILL.md",
        kind: FileKind::AgentSkill,
        primary: Some("agents-md"),
        readers: SHARED_SKILL_READERS,
        source: AGENT_SKILLS_SPEC,
        checked_on: AGENT_SKILLS_CHECKED_ON,
    },
];

pub(crate) fn entry_reads_path(host: &str, entry: &Entry, rel: &str) -> bool {
    entry_reads(host, entry)
        && !(host == "pi" && entry.kind == FileKind::AntigravityAgent && rel.ends_with(".chain.md"))
}

/// A primary and an additional documented reader both need independent read errors.
pub(crate) fn entry_reads(host: &str, entry: &Entry) -> bool {
    entry.primary == Some(host) || entry.readers.iter().any(|reader| reader.host == host)
}
