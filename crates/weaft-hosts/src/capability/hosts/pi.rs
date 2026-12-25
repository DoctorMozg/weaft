//! Pi host data: the base view and the opt-in pi-subagents view (ADR 0019).

use super::{HOST_DESCRIPTION, HOST_NAME, PORTABLE_SKILL_FIELDS};
use crate::capability::cells::{drop_cell, project_yaml};
use crate::capability::{
    AgentLayout, AskUserSupport, FieldRule, FieldSource, FrontmatterDialect, HostCapabilities,
    KindCapabilitiesTable, Locations, NativeTools, OperationProfile, PermissionModel, SkillLayout,
};
use crate::kind::ArtifactKind;
use crate::tokens::Tokenizer;

const PI_AGENT_FIELDS: &[FieldRule] = &[
    HOST_NAME,
    HOST_DESCRIPTION,
    FieldRule {
        canonical: FieldSource::TopLevel("tools"),
        emitted: Some("tools"),
        transform: true,
    },
    FieldRule {
        canonical: FieldSource::Const {
            field: "extensions",
            value: "",
        },
        emitted: Some("extensions"),
        transform: true,
    },
    FieldRule {
        canonical: FieldSource::Const {
            field: "subagentOnlyExtensions",
            value: "",
        },
        emitted: Some("subagentOnlyExtensions"),
        transform: true,
    },
];

const fn pi_kinds(subagents: bool) -> KindCapabilitiesTable {
    KindCapabilitiesTable([
        drop_cell(ArtifactKind::Instruction),
        project_yaml(
            ArtifactKind::Skill,
            ".pi/skills/{name}/SKILL.md",
            PORTABLE_SKILL_FIELDS,
        ),
        if subagents {
            project_yaml(
                ArtifactKind::Subagent,
                ".pi/agents/{name}.md",
                PI_AGENT_FIELDS,
            )
        } else {
            drop_cell(ArtifactKind::Subagent)
        },
        drop_cell(ArtifactKind::Command),
        drop_cell(ArtifactKind::McpServer),
        drop_cell(ArtifactKind::Settings),
        drop_cell(ArtifactKind::Plugin),
        drop_cell(ArtifactKind::Hook),
        drop_cell(ArtifactKind::Ignore),
    ])
}

const PI_OPERATIONS: OperationProfile = OperationProfile {
    tools: NativeTools {
        read_file: Some("read"),
        search_text: None,
        edit_file: Some("edit"),
        shell: Some("bash"),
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
        instructions_path_project: None,
        instructions_path_user: None,
        rules_dir_project: None,
        skills_dir_project: None,
        memory_dir_project: None,
    },
    adapted_agent_calls: &[],
    unverified_events: &[],
};

pub const PI: HostCapabilities = HostCapabilities {
    id: "pi",
    display_name: "Pi",
    init_default: false,
    implicit_target: false,
    supports_tool_allowlist: false,
    supports_per_skill_model: false,
    supports_assets: true,
    supports_slash_commands: true,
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
    skill_layout: SkillLayout::PiSkill,
    frontmatter_dialect: FrontmatterDialect::YamlDashes,
    kinds: pi_kinds(false),
    package: None,
    hook_dialect: None,
    operations: PI_OPERATIONS,
    models: None,
};

/// Manifest value for the pinned unscoped nicobailon/pi-subagents extension.
pub const PI_SUBAGENTS_VERSION: &str = "pi-subagents-0.90.0";

/// The opt-in Pi capability view, with the same public target ID as base Pi.
pub const PI_SUBAGENTS: HostCapabilities = HostCapabilities {
    supports_subagents: true,
    subagent_tool: Some("subagent"),
    agent_layout: AgentLayout::PiAgents,
    agent_supports_tools: true,
    kinds: pi_kinds(true),
    operations: PI_OPERATIONS,
    models: None,
    ..PI
};
