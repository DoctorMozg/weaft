//! Installed file kinds and the Codex instruction names that map to them.

use std::path::Path;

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
    CursorCommand,
    OpencodeSkill,
    OpencodeAgent,
    AgentSkill,
    AntigravityRule,
    AntigravityMemory,
    AntigravityAgent,
    PiSkill,
    PiAgent,
    Prompt,
    PluginManifest,
    MarketplaceManifest,
    HookConfig,
    HostSettings,
}

impl FileKind {
    /// Whether this input uses JSON rather than Markdown.
    pub(crate) fn is_json(self) -> bool {
        matches!(
            self,
            Self::PluginManifest
                | Self::MarketplaceManifest
                | Self::HookConfig
                | Self::HostSettings
        )
    }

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
            Self::CursorCommand => "cursor-command",
            Self::OpencodeSkill => "opencode-skill",
            Self::OpencodeAgent => "opencode-agent",
            Self::AgentSkill => "agent-skill",
            Self::AntigravityRule => "antigravity-rule",
            Self::AntigravityMemory => "antigravity-memory",
            Self::AntigravityAgent => "antigravity-agent",
            Self::PiSkill => "pi-skill",
            Self::PiAgent => "pi-agent",
            Self::Prompt => "prompt",
            Self::PluginManifest => "plugin-manifest",
            Self::MarketplaceManifest => "marketplace-manifest",
            Self::HookConfig => "hook-config",
            Self::HostSettings => "host-settings",
        }
    }
}

pub(crate) const CODEX_DOCS: [(&str, FileKind); 2] = [
    ("AGENTS.override.md", FileKind::AgentsOverride),
    ("AGENTS.md", FileKind::AgentsMd),
];

/// Match installed names without changing other hosts' discovery classifications.
pub(crate) fn codex_doc_kind(path: &Path) -> Option<FileKind> {
    let name = path.file_name()?;
    CODEX_DOCS
        .iter()
        .find_map(|(candidate, kind)| (name == *candidate).then_some(*kind))
}
