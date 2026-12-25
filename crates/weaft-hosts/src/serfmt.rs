//! The output format a capability cell names. Framing itself is part of emission, so it
//! lives in `weaft-targets` (ADR-0006).

use serde::Serialize;

/// How an artifact's mapped fields and rendered body are framed into the emitted file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SerFormat {
    /// Fenced YAML frontmatter (`---\n...\n---`) followed by the rendered Markdown body —
    /// the Claude/opencode skill and subagent shape.
    YamlFrontmatterMarkdown,
    /// Cursor's `.mdc` rule format: a YAML-frontmatter Markdown variant Cursor reads as a
    /// rule file. Kept distinct so the matrix can name the `.mdc` extension and dialect.
    Mdc,
    /// Plain Markdown with no frontmatter block — the merged `AGENTS.md` / `CLAUDE.md`
    /// instruction shape.
    PlainMarkdown,
    /// A TOML document where the rendered body is carried as a field (Codex subagent
    /// `developer_instructions`), not as a trailing prose block.
    Toml,
    /// A JSON document — the whole emitted file is the serialized singleton value
    /// (`settings.json`, `.mcp.json`); there is no separate body.
    Json,
}

#[cfg(test)]
#[path = "serfmt_tests.rs"]
mod tests;
