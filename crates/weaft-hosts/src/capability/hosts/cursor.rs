//! Cursor host data. Docs: <https://cursor.com/docs/subagents> (checked 2026-05).

use crate::capability::cells::{drop_cell, skill_token_budget};
use crate::capability::{
    AgentLayout, AskUserSupport, Disposition, FieldMap, FieldRule, FieldSource, FrontmatterDialect,
    HostCapabilities, KindCapabilities, KindCapabilitiesTable, Layout, PackageSpec,
    PermissionModel, PluginCell, SkillLayout,
};
use crate::kind::ArtifactKind;
use crate::serfmt::SerFormat;
use crate::tokens::Tokenizer;

// Cursor skill rules carry no `name`: the `.mdc` format omits it.
const CURSOR_SKILL_FIELDS: &[FieldRule] = &[
    FieldRule {
        canonical: FieldSource::TopLevel("description"),
        emitted: Some("description"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("globs"),
        emitted: Some("globs"),
        transform: false,
    },
    // Emitted camelCase, as Cursor expects.
    FieldRule {
        canonical: FieldSource::TargetOverride("always_apply"),
        emitted: Some("alwaysApply"),
        transform: false,
    },
];

const CURSOR_SUBAGENT_FIELDS: &[FieldRule] = &[
    FieldRule {
        canonical: FieldSource::TopLevel("name"),
        emitted: Some("name"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TopLevel("description"),
        emitted: Some("description"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TopLevel("model"),
        emitted: Some("model"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TopLevel("readonly"),
        emitted: Some("readonly"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TopLevel("is_background"),
        emitted: Some("is_background"),
        transform: false,
    },
];

const fn cursor_kinds() -> KindCapabilitiesTable {
    KindCapabilitiesTable([
        drop_cell(ArtifactKind::Instruction),
        // 1 Skill
        KindCapabilities {
            kind: ArtifactKind::Skill,
            disposition: Disposition::Native,
            layout: Layout {
                path_template: "rules/{name}.mdc",
                merge: false,
            },
            format: SerFormat::Mdc,
            frontmatter_dialect: Some(FrontmatterDialect::YamlDashes),
            field_map: FieldMap(CURSOR_SKILL_FIELDS),
            budget: Some(skill_token_budget(6000)),
            omitted_on_purpose: &[],
            plugin: PluginCell::native("rules/{name}.mdc", false),
        },
        // 2 Subagent
        KindCapabilities {
            kind: ArtifactKind::Subagent,
            disposition: Disposition::Native,
            layout: Layout {
                path_template: "agents/{name}.md",
                merge: false,
            },
            format: SerFormat::YamlFrontmatterMarkdown,
            frontmatter_dialect: Some(FrontmatterDialect::YamlDashes),
            field_map: FieldMap(CURSOR_SUBAGENT_FIELDS),
            budget: None,
            omitted_on_purpose: &[],
            plugin: PluginCell::native("agents/{name}.md", false),
        },
        drop_cell(ArtifactKind::Command),
        drop_cell(ArtifactKind::McpServer),
        drop_cell(ArtifactKind::Settings),
        drop_cell(ArtifactKind::Plugin),
        drop_cell(ArtifactKind::Hook),
        drop_cell(ArtifactKind::Ignore),
    ])
}

pub const CURSOR: HostCapabilities = HostCapabilities {
    id: "cursor",
    display_name: "Cursor",
    init_default: true,
    implicit_target: true,
    supports_tool_allowlist: false,
    supports_per_skill_model: false,
    supports_assets: false,
    supports_slash_commands: false,
    supports_mcp: true,
    // Cursor gained first-class subagents (.cursor/agents/<name>.md) — validated 2026-05.
    supports_subagents: true,
    subagent_tool: Some("Agent"),
    agent_layout: AgentLayout::CursorAgents,
    agent_supports_tools: false,
    agent_supports_readonly: true,
    permission_model: PermissionModel::Implicit,
    ask_user_syntax: "Output a clear question in the chat panel and wait for the user's reply.",
    // Non-blocking clarifying-question tool (Cursor 2.4); schema undocumented, so no named
    // primitive — guidance references it as "the ask question tool". Usable in subagents.
    ask_user_support: AskUserSupport::NonBlocking,
    ask_user_primitive: None,
    ask_user_in_subagents: true,
    max_skill_tokens: Some(6000),
    tokenizer: Tokenizer::Cl100kBase,
    skill_layout: SkillLayout::CursorMdc,
    frontmatter_dialect: FrontmatterDialect::YamlDashes,
    kinds: cursor_kinds(),
    package: Some(PackageSpec::new(
        Some(".cursor-plugin/plugin.json"),
        Some(".cursor-plugin/marketplace.json"),
        None,
        false,
    )),
    hook_dialect: None,
};
