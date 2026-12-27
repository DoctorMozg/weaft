//! Codex host data.

use super::CLAUDE_SKILL_FIELDS;
use crate::budget::{Budget, BudgetSeverity, BudgetUnit};
use crate::capability::cells::{drop_cell, merged_markdown_cell, package_hook_cell};
use crate::capability::{
    AgentLayout, AskUserSupport, Disposition, EffortRules, EffortValues, FieldMap, FieldRule,
    FieldSource, FrontmatterDialect, HostCapabilities, KindCapabilities, KindCapabilitiesTable,
    Layout, Locations, ModelNames, ModelRules, NativeTools, OmittedField, OperationProfile,
    PackageSpec, PermissionModel, PluginCell, PluginDisposition, SkillLayout,
};
use crate::hooks::CODEX_HOOKS;
use crate::kind::ArtifactKind;
use crate::serfmt::SerFormat;
use crate::tokens::Tokenizer;

// Codex subagent is a TOML document; its rendered body is carried in `developer_instructions`
// (flagged transform, encoded by the serializer), not appended as prose.
const CODEX_SUBAGENT_FIELDS: &[FieldRule] = &[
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
    // ADR-0030: native pins come only from the effective `targets.codex` block.
    FieldRule {
        canonical: FieldSource::TargetOverride("model"),
        emitted: Some("model"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("model_reasoning_effort"),
        emitted: Some("model_reasoning_effort"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TopLevel("developer_instructions"),
        emitted: Some("developer_instructions"),
        transform: true,
    },
];

// ADR-0015 §3: codex subagents have no background key, so `is_background` drops by design.
const CODEX_SUBAGENT_OMITTED: &[OmittedField] = &[OmittedField {
    key: "is_background",
    source: "https://learn.chatgpt.com/docs/agent-configuration/subagents",
    checked_on: "2026-12-10",
}];

const fn codex_kinds() -> KindCapabilitiesTable {
    KindCapabilitiesTable([
        // 0 Instruction — merged AGENTS.md with the one concrete HARD byte budget:
        // Codex silently truncates this file past ~32 KiB.
        merged_markdown_cell(
            ArtifactKind::Instruction,
            "AGENTS.md",
            Some(Budget {
                limit: 32_768,
                unit: BudgetUnit::Bytes,
                severity: BudgetSeverity::Hard,
                source: "Codex AGENTS.md ~32 KiB cap (ADR-0005)",
            }),
        ),
        // 1 Skill — Agent Skills YAML-frontmatter standard.
        KindCapabilities {
            kind: ArtifactKind::Skill,
            disposition: Disposition::Native,
            layout: Layout {
                path_template: ".agents/skills/{name}/SKILL.md",
                merge: false,
            },
            format: SerFormat::YamlFrontmatterMarkdown,
            frontmatter_dialect: Some(FrontmatterDialect::YamlDashes),
            field_map: FieldMap(CLAUDE_SKILL_FIELDS),
            budget: None,
            omitted_on_purpose: &[],
            plugin: PluginCell::native("skills/{name}/SKILL.md", true),
        },
        // 2 Subagent — TOML document.
        KindCapabilities {
            kind: ArtifactKind::Subagent,
            disposition: Disposition::Native,
            layout: Layout {
                path_template: ".codex/agents/{name}.toml",
                merge: false,
            },
            format: SerFormat::Toml,
            frontmatter_dialect: Some(FrontmatterDialect::Toml),
            field_map: FieldMap(CODEX_SUBAGENT_FIELDS),
            budget: None,
            omitted_on_purpose: CODEX_SUBAGENT_OMITTED,
            plugin: PluginCell::reference_file("roles/{name}.md"),
        },
        drop_cell(ArtifactKind::Command),
        KindCapabilities {
            format: SerFormat::Json,
            plugin: PluginCell {
                disposition: PluginDisposition::NativeOptIn,
                ..PluginCell::native(".codex-plugin/mcp.json", false)
            },
            ..drop_cell(ArtifactKind::McpServer)
        },
        drop_cell(ArtifactKind::Settings),
        drop_cell(ArtifactKind::Plugin),
        package_hook_cell(),
        drop_cell(ArtifactKind::Ignore),
    ])
}

const CODEX_OPERATIONS: OperationProfile = OperationProfile {
    tools: NativeTools {
        read_file: None,
        search_text: None,
        edit_file: Some("apply_patch"),
        shell: None,
        web_search: None,
        web_fetch: None,
        send_message: Some("send_input"),
        tool_search: None,
        task_create: None,
        delegate_worktree: None,
        spawn_agent: Some("spawn_agent"),
    },
    tool_labels: &[],
    locations: Locations {
        plugin_root_runtime: Some("${PLUGIN_ROOT}"),
        skill_dir_runtime: Some("<directory containing this SKILL.md>"),
        instructions_path_project: Some("AGENTS.md"),
        instructions_path_user: Some("~/.codex/AGENTS.md"),
        rules_dir_project: None,
        skills_dir_project: Some(".agents/skills"),
        memory_dir_project: None,
    },
    adapted_agent_calls: &[
        "parallel",
        "background",
        "wait",
        "send_message",
        "cancel_agent",
    ],
    unverified_events: &[
        "session_start",
        "session_end",
        "before_prompt",
        "before_tool",
        "after_tool",
        "after_file_change",
        "after_question",
        "before_compact",
        "after_compact",
        "agent_start",
        "agent_stop",
        "turn_end",
    ],
};

const CODEX_MODELS: ModelRules = ModelRules {
    names: ModelNames::AnyButInherit,
    reads_role_model: false,
    writes_inherit: false,
    flagship: None,
    effort: Some(EffortRules {
        field: "model_reasoning_effort",
        values: EffortValues::DatedTable,
        reads_legacy_field: false,
    }),
};

pub const CODEX: HostCapabilities = HostCapabilities {
    id: "codex",
    display_name: "OpenAI Codex",
    init_default: false,
    implicit_target: true,
    supports_tool_allowlist: false,
    supports_per_skill_model: false,
    // Agent Skills standard: a skill dir may bundle scripts/, references/, assets/.
    supports_assets: true,
    supports_slash_commands: false,
    supports_mcp: true,
    supports_subagents: true,
    // Codex invokes a subagent by referring to it by name, not via a named delegation tool.
    subagent_tool: None,
    agent_layout: AgentLayout::CodexAgents,
    agent_supports_tools: false,
    agent_supports_readonly: false,
    // OS-sandbox enforced (Seatbelt / bubblewrap+seccomp) × an approval policy.
    permission_model: PermissionModel::Sandboxed,
    ask_user_syntax: "Ask the user before crossing the sandbox boundary; Codex gates approvals itself.",
    // Codex has experimental runtime elicitation (`tool/requestUserInput`, MCP elicitations)
    // but nothing an emitted SKILL.md / agent TOML can declare — so guidance stays prose.
    ask_user_support: AskUserSupport::None,
    ask_user_primitive: None,
    ask_user_in_subagents: false,
    max_skill_tokens: None,
    tokenizer: Tokenizer::O200kBase,
    skill_layout: SkillLayout::CodexSkill,
    // Subagents are TOML documents (name/description/developer_instructions). Skills follow
    // the Agent Skills YAML-frontmatter standard; this names the headline subagent dialect.
    frontmatter_dialect: FrontmatterDialect::Toml,
    kinds: codex_kinds(),
    package: Some(
        PackageSpec::new(
            Some(".codex-plugin/plugin.json"),
            Some(".agents/plugins/marketplace.json"),
            None,
            true,
        )
        .with_discovery_paths(&[".mcp.json", "mcp.json", "plugin.json", ".app.json"]),
    ),
    hook_dialect: Some(&CODEX_HOOKS),
    operations: CODEX_OPERATIONS,
    models: Some(CODEX_MODELS),
};
