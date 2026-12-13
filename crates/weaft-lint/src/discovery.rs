//! Read-side layout metadata, independent of compiler emission paths.

use std::collections::BTreeSet;
use std::str::RSplit;

use crate::context::CheckedFile;
use crate::hosts::resolve_host;

/// Installed file kind reported by the linter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    ClaudeSkill,
    ClaudeSubagent,
    ClaudeCommand,
    ClaudeRule,
    ClaudeMemory,
    AgentsMd,
    AgentsOverride,
    CursorRule,
    CursorAgent,
    OpencodeSkill,
    OpencodeAgent,
    AgentSkill,
    Prompt,
}

impl FileKind {
    /// Stable kebab-case name used in reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeSkill => "claude-skill",
            Self::ClaudeSubagent => "claude-subagent",
            Self::ClaudeCommand => "claude-command",
            Self::ClaudeRule => "claude-rule",
            Self::ClaudeMemory => "claude-memory",
            Self::AgentsMd => "agents-md",
            Self::AgentsOverride => "agents-override",
            Self::CursorRule => "cursor-rule",
            Self::CursorAgent => "cursor-agent",
            Self::OpencodeSkill => "opencode-skill",
            Self::OpencodeAgent => "opencode-agent",
            Self::AgentSkill => "agent-skill",
            Self::Prompt => "prompt",
        }
    }
}

/// A host that also reads a layout whose primary host is different.
pub struct Reader {
    pub host: &'static str,
    #[cfg_attr(not(test), expect(dead_code, reason = "retained as reader provenance"))]
    pub source: &'static str,
    #[cfg_attr(not(test), expect(dead_code, reason = "retained as reader provenance"))]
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
const OPENCODE_AGENTS: &str = "https://opencode.ai/docs/migrate-v1/#agent-files";
const AGENT_SKILLS_SPEC: &str =
    "https://agentskills.io/client-implementation/adding-skills-support#where-to-scan";
const CODEX_AGENTS: &str = "https://learn.chatgpt.com/docs/agent-configuration/agents-md";
const CHECKED_ON: &str = "2026-12-10";
const SHARED_SKILL_READERS_CHECKED_ON: &str = "2026-12-11";
const OPENCODE_CHECKED_ON: &str = "2026-12-13";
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

/// Find the first entry whose pattern matches the slash-separated path suffix.
pub fn classify(rel: &str) -> Option<&'static Entry> {
    let path: Vec<_> = rel
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    TABLE
        .iter()
        .find(|entry| matches_suffix(entry.pattern.rsplit('/'), &path))
}

/// Match from the end so only complete path components can satisfy a pattern.
fn matches_suffix(mut pattern: RSplit<'_, char>, mut path: &[&str]) -> bool {
    while let Some(part) = pattern.next() {
        if part == "**" {
            return (0..=path.len())
                .rev()
                .any(|remaining| matches_suffix(pattern.clone(), &path[..remaining]));
        }

        let Some((name, prefix)) = path.split_last() else {
            return false;
        };
        let matches = match part.strip_prefix('*') {
            Some(suffix) => name.ends_with(suffix),
            None => *name == part,
        };
        if !matches {
            return false;
        }
        path = prefix;
    }
    true
}

/// Infer selectable hosts from primary layouts only.
pub fn infer_hosts(files: &[CheckedFile]) -> BTreeSet<&'static str> {
    files
        .iter()
        .filter_map(|file| file.entry?.primary)
        .filter_map(resolve_host)
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{FileKind, TABLE, classify};
    use std::collections::BTreeSet;

    /// The approved read-side rows, in report order for this fixture tree.
    pub(crate) const FIXTURES: &[(&str, FileKind, &str, &[&str])] = &[
        (
            ".agents/skills/x/SKILL.md",
            FileKind::AgentSkill,
            "agents-md",
            &["codex", "cursor", "opencode"],
        ),
        (
            ".claude/CLAUDE.md",
            FileKind::ClaudeMemory,
            "claude-code",
            &[],
        ),
        (
            ".claude/agents/nested/a.md",
            FileKind::ClaudeSubagent,
            "claude-code",
            &["cursor"],
        ),
        (
            ".claude/commands/a.md",
            FileKind::ClaudeCommand,
            "claude-code",
            &[],
        ),
        (
            ".claude/rules/nested/a.md",
            FileKind::ClaudeRule,
            "claude-code",
            &[],
        ),
        (
            ".claude/skills/dist/SKILL.md",
            FileKind::ClaudeSkill,
            "claude-code",
            &[],
        ),
        (".cursor/agents/a.md", FileKind::CursorAgent, "cursor", &[]),
        (
            ".opencode/agent/a.md",
            FileKind::OpencodeAgent,
            "opencode",
            &[],
        ),
        (
            ".opencode/skills/a/SKILL.md",
            FileKind::OpencodeSkill,
            "opencode",
            &[],
        ),
        (
            "AGENTS.md",
            FileKind::AgentsMd,
            "agents-md",
            &["claude-code", "codex", "cursor", "opencode"],
        ),
        (
            "CLAUDE.local.md",
            FileKind::ClaudeMemory,
            "claude-code",
            &[],
        ),
        (
            "CLAUDE.md",
            FileKind::ClaudeMemory,
            "claude-code",
            &["opencode"],
        ),
        (
            "pkg/AGENTS.md",
            FileKind::AgentsMd,
            "agents-md",
            &["claude-code", "codex", "cursor", "opencode"],
        ),
        (
            "pkg/CLAUDE.md",
            FileKind::ClaudeMemory,
            "claude-code",
            &["opencode"],
        ),
        (
            "some/dir/.cursor/rules/nested/a.mdc",
            FileKind::CursorRule,
            "cursor",
            &[],
        ),
        (
            "some/dir/AGENTS.override.md",
            FileKind::AgentsOverride,
            "codex",
            &[],
        ),
    ];

    #[test]
    fn discovery_rows_identify_their_primary_and_readers() {
        let mut covered_patterns = BTreeSet::new();
        for (path, kind, primary, readers) in FIXTURES {
            let entry = classify(path).unwrap_or_else(|| panic!("unrecognized path {path}"));
            covered_patterns.insert(entry.pattern);
            let mut actual_readers: Vec<_> =
                entry.readers.iter().map(|reader| reader.host).collect();
            actual_readers.sort_unstable();

            assert_eq!(entry.kind, *kind, "{path}");
            assert_eq!(entry.primary, Some(*primary), "{path}");
            assert_eq!(actual_readers.as_slice(), *readers, "{path}");
        }
        assert_eq!(covered_patterns.len(), TABLE.len());
    }

    #[test]
    fn discovery_matches_suffixes_at_component_boundaries() {
        for path in [".claude/agents/a.md", "pkg/.claude/agents/team/a.md"] {
            assert_eq!(
                classify(path).map(|entry| entry.kind),
                Some(FileKind::ClaudeSubagent)
            );
        }
        for path in [
            "pkg/not.claude/agents/a.md",
            ".claude/skills/team/a/SKILL.md",
            ".cursor/agents/team/a.md",
            ".cursor/rules/a.md",
            ".opencode/agent/team/a.md",
            ".claude/agents/a.md/README.txt",
        ] {
            assert!(classify(path).is_none(), "matched {path}");
        }
    }

    #[test]
    fn kinds_have_kebab_case_report_names() {
        assert_eq!(FileKind::AgentsOverride.as_str(), "agents-override");
        assert_eq!(FileKind::Prompt.as_str(), "prompt");
    }
}
