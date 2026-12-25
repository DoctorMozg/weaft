//! Antigravity workspace customizations (ADR 0019).

use super::{HOST_DESCRIPTION, HOST_NAME, PORTABLE_SKILL_FIELDS};
use crate::budget::{Budget, BudgetSeverity, BudgetUnit};
use crate::capability::cells::{drop_cell, project_yaml};
use crate::capability::{
    AgentLayout, AskUserSupport, FieldRule, FieldSource, FrontmatterDialect, HostCapabilities,
    KindCapabilities, KindCapabilitiesTable, Locations, ModelNames, ModelRules, NativeTools,
    OperationProfile, PermissionModel, SkillLayout,
};
use crate::hooks::ANTIGRAVITY_HOOKS;
use crate::kind::ArtifactKind;
use crate::tokens::Tokenizer;

const ANTIGRAVITY_RULE_FIELDS: &[FieldRule] = &[FieldRule {
    canonical: FieldSource::Const {
        field: "trigger",
        value: "always_on",
    },
    emitted: Some("trigger"),
    transform: false,
}];
const ANTIGRAVITY_AGENT_FIELDS: &[FieldRule] = &[
    HOST_NAME,
    HOST_DESCRIPTION,
    // ADR-0030: the canonical alias maps through `model_aliases` unless a native override exists.
    FieldRule {
        canonical: FieldSource::TopLevel("model"),
        emitted: Some("model"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::Const {
            field: "subagent",
            value: "true",
        },
        emitted: Some("subagent"),
        transform: true,
    },
    // ADR-0035: the optional Boolean `main_agent` flag; its registry default is `false`.
    FieldRule {
        canonical: FieldSource::TopLevel("main_agent"),
        emitted: Some("mainAgent"),
        transform: false,
    },
];

const fn antigravity_kinds() -> KindCapabilitiesTable {
    KindCapabilitiesTable([
        KindCapabilities {
            budget: Some(Budget {
                limit: 24_000,
                unit: BudgetUnit::Bytes,
                severity: BudgetSeverity::Hard,
                source: "https://antigravity.google/docs/rules/#size-limits-and-token-budgets",
            }),
            ..project_yaml(
                ArtifactKind::Instruction,
                ".agents/rules/{name}.md",
                ANTIGRAVITY_RULE_FIELDS,
            )
        },
        project_yaml(
            ArtifactKind::Skill,
            ".agents/skills/{name}/SKILL.md",
            PORTABLE_SKILL_FIELDS,
        ),
        project_yaml(
            ArtifactKind::Subagent,
            ".agents/agents/{name}.md",
            ANTIGRAVITY_AGENT_FIELDS,
        ),
        drop_cell(ArtifactKind::Command),
        drop_cell(ArtifactKind::McpServer),
        drop_cell(ArtifactKind::Settings),
        drop_cell(ArtifactKind::Plugin),
        drop_cell(ArtifactKind::Hook),
        drop_cell(ArtifactKind::Ignore),
    ])
}

const ANTIGRAVITY_OPERATIONS: OperationProfile = OperationProfile {
    tools: NativeTools {
        read_file: Some("read_file"),
        search_text: None,
        edit_file: Some("edit_file"),
        shell: Some("run_command"),
        web_search: Some("search_web"),
        web_fetch: None,
        send_message: Some("send_message"),
        tool_search: None,
        task_create: Some("update_steps"),
        delegate_worktree: None,
        spawn_agent: None,
    },
    tool_labels: &[("ask_user", "ask_question"), ("tool_search", "tool_search")],
    locations: Locations {
        plugin_root_runtime: Some("${PLUGIN_ROOT}"),
        skill_dir_runtime: Some("<directory containing this SKILL.md>"),
        instructions_path_project: Some("AGENTS.md"),
        instructions_path_user: Some("~/.gemini/config/AGENTS.md"),
        rules_dir_project: Some(".agents/rules"),
        skills_dir_project: Some(".agents/skills"),
        memory_dir_project: None,
    },
    adapted_agent_calls: &[
        "parallel",
        "background",
        "wait",
        "send_message",
        "cancel_agent",
        "resume_agent",
    ],
    unverified_events: &[
        "session_start",
        "before_tool",
        "after_tool",
        "after_file_change",
        "after_question",
        "turn_end",
    ],
};

const ANTIGRAVITY_MODELS: ModelRules = ModelRules {
    names: ModelNames::DatedTable,
    reads_role_model: false,
    writes_inherit: true,
    flagship: None,
    effort: None,
};

pub const ANTIGRAVITY: HostCapabilities = HostCapabilities {
    id: "antigravity",
    display_name: "Antigravity",
    init_default: false,
    implicit_target: false,
    supports_tool_allowlist: false,
    supports_per_skill_model: false,
    supports_assets: true,
    supports_slash_commands: true,
    supports_mcp: false,
    supports_subagents: true,
    subagent_tool: Some("invoke_subagent"),
    agent_layout: AgentLayout::AntigravityAgents,
    agent_supports_tools: false,
    agent_supports_readonly: false,
    permission_model: PermissionModel::Explicit,
    ask_user_syntax: "Ask the user explicitly before any destructive action.",
    ask_user_support: AskUserSupport::None,
    ask_user_primitive: None,
    ask_user_in_subagents: false,
    max_skill_tokens: None,
    tokenizer: Tokenizer::GeminiApprox,
    skill_layout: SkillLayout::CodexSkill,
    frontmatter_dialect: FrontmatterDialect::YamlDashes,
    kinds: antigravity_kinds(),
    package: None,
    hook_dialect: Some(&ANTIGRAVITY_HOOKS),
    operations: ANTIGRAVITY_OPERATIONS,
    models: Some(ANTIGRAVITY_MODELS),
};
