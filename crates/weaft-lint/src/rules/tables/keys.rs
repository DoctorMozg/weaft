//! Read-side frontmatter keys and documented values.

use crate::file_kind::FileKind::{
    self, AgentSkill, ClaudeCommand, ClaudeRule, ClaudeSkill, ClaudeSubagent, CursorAgent,
    CursorRule, OpencodeAgent, OpencodeSkill,
};

pub const CLAUDE_SKILLS: &str = "https://code.claude.com/docs/en/skills#frontmatter-reference";
pub const CLAUDE_AGENTS: &str = "https://code.claude.com/docs/en/sub-agents#frontmatter-reference";
pub const CLAUDE_SKIPS: &str =
    "https://code.claude.com/docs/en/sub-agents#subagent-files-claude-code-skips";
const CLAUDE_MODELS: &str = "https://code.claude.com/docs/en/model-config";
pub const CURSOR_RULES: &str = "https://docs.grok.com/build/agents-window/rules#rule-anatomy";
pub const CHECKED_ON: &str = "2026-12-10";
pub const MODEL_CHECKED_ON: &str = "2026-12-12";
const OPENCODE_CHECKED_ON: &str = "2026-12-13";
const CLAUDE_RULES: &str = "https://code.claude.com/docs/en/memory#rule-frontmatter-reference";
const CURSOR_AGENTS: &str =
    "https://docs.grok.com/build/agents-window/subagents#configuration-fields";
const AGENT_SKILLS: &str = "https://agentskills.io/specification#frontmatter";
const OPENCODE_SKILLS: &str = "https://opencode.ai/docs/skills/";
const OPENCODE_SKILLS_MIGRATION: &str = "https://opencode.ai/docs/migrate-v1/#skill-files";
const OPENCODE_AGENTS: &str = "https://opencode.ai/docs/agents/";

/// Evidence that a key has no effect on the reader.
#[derive(Clone, Copy)]
pub enum IgnoreReason {
    /// The host documents that the key is ignored.
    Documented,
    /// Omission from the documentation supports an advisory finding.
    Undocumented,
    /// The host ignores this key only when the rule always applies.
    AlwaysApply,
}

/// How the reader handles an installed frontmatter key.
#[derive(Clone, Copy)]
pub enum KeyStatus {
    Accepted,
    Ignored(IgnoreReason),
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "no verified native rejection row yet")
    )]
    Rejected(&'static str),
}

/// Handling and provenance for one host, file kind and key.
pub struct KeyRow {
    pub host: &'static str,
    pub kind: FileKind,
    /// A wildcard applies when the host explicitly ignores all other keys in this kind.
    pub key: &'static str,
    pub status: KeyStatus,
    pub restricts: bool,
    pub source: &'static str,
    pub checked_on: &'static str,
}

use IgnoreReason::{AlwaysApply, Documented, Undocumented};
use KeyStatus::{Accepted, Ignored};

/// Expand adjacent keys having the same host, behavior and provenance.
macro_rules! key_rows {
    (@rows [$($out:expr,)*]) => {
        pub static KEYS: &[KeyRow] = &[$($out),*];
    };
    (
        @rows [$($out:expr,)*]
        ($host:literal, $kind:ident, $status:expr, $restricts:literal, $source:ident) => [$($key:literal),+ $(,)?],
        $($rest:tt)*
    ) => {
        key_rows!(
            @rows [
                $($out,)*
                $(KeyRow {
                    host: $host,
                    kind: $kind,
                    key: $key,
                    status: $status,
                    restricts: $restricts,
                    source: $source,
                    checked_on: CHECKED_ON,
                },)+
            ]
            $($rest)*
        );
    };
    (
        @rows [$($out:expr,)*]
        ($host:literal, $kind:ident, $status:expr, $restricts:literal, $source:ident, $checked_on:ident) => [$($key:literal),+ $(,)?],
        $($rest:tt)*
    ) => {
        key_rows!(
            @rows [
                $($out,)*
                $(KeyRow {
                    host: $host,
                    kind: $kind,
                    key: $key,
                    status: $status,
                    restricts: $restricts,
                    source: $source,
                    checked_on: $checked_on,
                },)+
            ]
            $($rest)*
        );
    };
    ($($input:tt)*) => {
        key_rows!(@rows [] $($input)*);
    };
}

key_rows! {
    ("claude-code", ClaudeSkill, Accepted, false, CLAUDE_SKILLS) => [
        "name", "description", "when_to_use", "argument-hint", "arguments",
        "disable-model-invocation", "user-invocable", "allowed-tools", "model", "effort",
        "context", "agent", "background", "hooks", "paths", "shell", "metadata", "license",
        "compatibility",
    ],
    ("claude-code", ClaudeSkill, Accepted, true, CLAUDE_SKILLS) => ["disallowed-tools"],
    ("claude-code", ClaudeSkill, Ignored(Documented), false, CLAUDE_SKILLS) => ["*"],
    ("claude-code", ClaudeCommand, Accepted, false, CLAUDE_SKILLS) => [
        "description", "when_to_use", "argument-hint", "arguments", "disable-model-invocation",
        "user-invocable", "allowed-tools", "model", "effort", "context", "agent", "background",
        "hooks", "shell", "metadata", "license", "compatibility",
    ],
    ("claude-code", ClaudeCommand, Accepted, true, CLAUDE_SKILLS) => ["disallowed-tools"],
    ("claude-code", ClaudeCommand, Ignored(Documented), false, CLAUDE_SKILLS) => ["name", "paths", "*"],
    ("claude-code", ClaudeSubagent, Accepted, false, CLAUDE_AGENTS) => [
        "name", "description", "model", "permissionMode", "maxTurns", "autoCompactWindow",
        "skills", "mcpServers", "hooks", "memory", "background", "omitClaudeMd", "effort",
        "isolation", "color", "initialPrompt", "experimental",
    ],
    ("claude-code", ClaudeSubagent, Accepted, true, CLAUDE_AGENTS) => ["tools", "disallowedTools"],
    ("claude-code", ClaudeSubagent, Ignored(Documented), true, CLAUDE_AGENTS) => ["readonly"],
    ("claude-code", ClaudeSubagent, Ignored(Documented), false, CLAUDE_AGENTS) => ["*"],
    ("claude-code", ClaudeRule, Accepted, false, CLAUDE_RULES) => ["paths"],
    ("claude-code", ClaudeRule, Ignored(Documented), false, CLAUDE_RULES) => ["*"],
    ("cursor", CursorRule, Accepted, false, CURSOR_RULES) => ["alwaysApply"],
    ("cursor", CursorRule, Ignored(AlwaysApply), false, CURSOR_RULES) => ["description", "globs"],
    ("cursor", CursorAgent, Accepted, false, CURSOR_AGENTS) => ["name", "description", "model", "is_background"],
    ("cursor", CursorAgent, Accepted, true, CURSOR_AGENTS) => ["readonly"],
    ("cursor", CursorAgent, Ignored(Undocumented), true, CURSOR_AGENTS) => ["tools"],
    ("cursor", ClaudeSubagent, Accepted, false, CURSOR_AGENTS) => ["name", "description", "model", "is_background"],
    ("cursor", ClaudeSubagent, Accepted, true, CURSOR_AGENTS) => ["readonly"],
    ("cursor", ClaudeSubagent, Ignored(Undocumented), true, CURSOR_AGENTS) => ["tools"],
    // opencode v2.4.4 probe (U2a_Probe_Opencode_V2): all 7 keys load cleanly. `name` and
    // `description` take effect; arbitrary `metadata` entries did not appear in `GET /api/skill`,
    // while OpenCode V2 explicitly documents the reserved key `metadata.opencode/autoinvoke: false`
    // to hide a skill from the model's available list (https://opencode.ai/docs/skills/#frontmatter).
    ("opencode", OpencodeSkill, Accepted, false, OPENCODE_SKILLS, OPENCODE_CHECKED_ON) => [
        "name", "description", "license", "compatibility", "metadata",
    ],
    // `allowed-tools` and `model` are omitted from opencode.ai/docs/skills/#frontmatter but load
    // cleanly without constraining execution in opencode v2.4.4. V1 docs state unknown fields are
    // silently ignored (https://opencode.ai/v1/docs/skills/#write-frontmatter) and the V2 migration
    // guide states existing V1 skill frontmatter is accepted as-is (OPENCODE_SKILLS_MIGRATION).
    // Retained as Accepted for compiler compatibility.
    ("opencode", OpencodeSkill, Accepted, false, OPENCODE_SKILLS_MIGRATION, OPENCODE_CHECKED_ON) => [
        "allowed-tools", "model",
    ],
    ("opencode", OpencodeAgent, Accepted, false, OPENCODE_AGENTS, OPENCODE_CHECKED_ON) => ["description", "mode", "model"],
    ("agents-md", AgentSkill, Accepted, false, AGENT_SKILLS) => ["name", "description", "license", "compatibility", "metadata", "allowed-tools"],
}

/// A documented set of string values for a key or nested key.
pub struct ValueRow {
    pub host: &'static str,
    pub kinds: &'static [FileKind],
    pub key: &'static str,
    pub nested: Option<&'static str>,
    pub values: &'static [&'static str],
    pub source: &'static str,
    pub checked_on: &'static str,
}

const SKILL_COMMAND: &[FileKind] = &[ClaudeSkill, ClaudeCommand];
const SUBAGENT: &[FileKind] = &[ClaudeSubagent];
const EFFORT: &[&str] = &["low", "medium", "high", "xhigh", "max"];

/// Keep the scope and provenance visible alongside each value set.
macro_rules! claude_value {
    ($kinds:ident, $key:literal, $nested:expr, $values:expr, $source:ident) => {
        ValueRow {
            host: "claude-code",
            kinds: $kinds,
            key: $key,
            nested: $nested,
            values: $values,
            source: $source,
            checked_on: CHECKED_ON,
        }
    };
}

pub static VALUES: &[ValueRow] = &[
    claude_value!(SKILL_COMMAND, "effort", None, EFFORT, CLAUDE_SKILLS),
    claude_value!(SKILL_COMMAND, "context", None, &["fork"], CLAUDE_SKILLS),
    claude_value!(
        SKILL_COMMAND,
        "shell",
        None,
        &["bash", "powershell"],
        CLAUDE_SKILLS
    ),
    claude_value!(
        SUBAGENT,
        "permissionMode",
        None,
        &[
            "default",
            "acceptEdits",
            "auto",
            "dontAsk",
            "bypassPermissions",
            "plan",
            "manual"
        ],
        CLAUDE_AGENTS
    ),
    claude_value!(
        SUBAGENT,
        "memory",
        None,
        &["user", "project", "local"],
        CLAUDE_AGENTS
    ),
    claude_value!(SUBAGENT, "effort", None, EFFORT, CLAUDE_AGENTS),
    claude_value!(SUBAGENT, "isolation", None, &["worktree"], CLAUDE_AGENTS),
    claude_value!(
        SUBAGENT,
        "color",
        None,
        &[
            "red", "blue", "green", "yellow", "purple", "orange", "pink", "cyan"
        ],
        CLAUDE_AGENTS
    ),
    claude_value!(
        SUBAGENT,
        "experimental",
        Some("cacheTtl"),
        &["5m", "1h"],
        CLAUDE_AGENTS
    ),
    claude_value!(
        SUBAGENT,
        "model",
        None,
        &["sonnet", "opus", "haiku", "fable", "inherit"],
        CLAUDE_AGENTS
    ),
    // Skill and command models accept /model aliases. The later check includes opusplan[1m].
    ValueRow {
        host: "claude-code",
        kinds: SKILL_COMMAND,
        key: "model",
        nested: None,
        values: &[
            "inherit",
            "default",
            "best",
            "fable",
            "sonnet",
            "opus",
            "haiku",
            "sonnet[1m]",
            "opus[1m]",
            "opusplan",
            "opusplan[1m]",
        ],
        source: CLAUDE_MODELS,
        checked_on: MODEL_CHECKED_ON,
    },
];
