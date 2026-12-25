//! Generic AGENTS.md host data. Docs: <https://agents.md> (checked 2026-05).

use crate::capability::cells::{drop_cell, merged_markdown_cell};
use crate::capability::{
    AgentLayout, AskUserSupport, FrontmatterDialect, HostCapabilities, KindCapabilitiesTable,
    Locations, NativeTools, OperationProfile, PermissionModel, SkillLayout,
};
use crate::kind::ArtifactKind;
use crate::tokens::Tokenizer;

const fn agents_md_kinds() -> KindCapabilitiesTable {
    KindCapabilitiesTable([
        // 0 Instruction — shares the merged AGENTS.md with skills.
        merged_markdown_cell(ArtifactKind::Instruction, "AGENTS.md", None),
        // 1 Skill — a section of the merged AGENTS.md, no frontmatter.
        merged_markdown_cell(ArtifactKind::Skill, "AGENTS.md", None),
        // 2 Subagent — agents-md has no subagent format, so it drops (warning).
        drop_cell(ArtifactKind::Subagent),
        drop_cell(ArtifactKind::Command),
        drop_cell(ArtifactKind::McpServer),
        drop_cell(ArtifactKind::Settings),
        drop_cell(ArtifactKind::Plugin),
        drop_cell(ArtifactKind::Hook),
        drop_cell(ArtifactKind::Ignore),
    ])
}

const AGENTS_MD_OPERATIONS: OperationProfile = OperationProfile {
    tools: NativeTools {
        read_file: None,
        search_text: None,
        edit_file: None,
        shell: None,
        web_search: None,
        web_fetch: None,
        send_message: None,
        tool_search: None,
        task_create: None,
        delegate_worktree: None,
        spawn_agent: None,
    },
    tool_labels: &[],
    locations: Locations {
        plugin_root_runtime: None,
        skill_dir_runtime: None,
        instructions_path_project: Some("AGENTS.md"),
        instructions_path_user: None,
        rules_dir_project: None,
        skills_dir_project: None,
        memory_dir_project: None,
    },
    adapted_agent_calls: &[],
    unverified_events: &[],
};

pub const AGENTS_MD: HostCapabilities = HostCapabilities {
    id: "agents-md",
    display_name: "AGENTS.md (generic)",
    init_default: false,
    implicit_target: true,
    supports_tool_allowlist: false,
    supports_per_skill_model: false,
    supports_assets: false,
    supports_slash_commands: false,
    supports_mcp: false,
    supports_subagents: false,
    subagent_tool: None,
    agent_layout: AgentLayout::None,
    agent_supports_tools: false,
    agent_supports_readonly: false,
    permission_model: PermissionModel::Explicit,
    ask_user_syntax: "Ask the user explicitly before any destructive action.",
    ask_user_support: AskUserSupport::None,
    ask_user_primitive: None,
    ask_user_in_subagents: false,
    max_skill_tokens: None,
    tokenizer: Tokenizer::Cl100kBase,
    skill_layout: SkillLayout::AgentsMd,
    frontmatter_dialect: FrontmatterDialect::None,
    kinds: agents_md_kinds(),
    package: None,
    hook_dialect: None,
    operations: AGENTS_MD_OPERATIONS,
    models: None,
};
