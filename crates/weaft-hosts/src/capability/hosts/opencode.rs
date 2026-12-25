//! opencode host data.

use super::CLAUDE_SKILL_FIELDS;
use crate::capability::cells::drop_cell;
use crate::capability::{
    AgentLayout, AskUserSupport, Disposition, FieldMap, FieldRule, FieldSource, FrontmatterDialect,
    HostCapabilities, KindCapabilities, KindCapabilitiesTable, Layout, Locations, ModelNames,
    ModelRules, NativeTools, OmittedField, OperationProfile, PackageSpec, PermissionModel,
    PluginCell, SkillLayout,
};
use crate::kind::ArtifactKind;
use crate::serfmt::SerFormat;
use crate::tokens::Tokenizer;

// ADR-0008: opencode derives the name from the filename and treats a Claude `tools` list as
// deprecated, so both are dropped; `mode: subagent` stops opencode defaulting the agent to `all`.
const OPENCODE_SUBAGENT_FIELDS: &[FieldRule] = &[
    FieldRule {
        canonical: FieldSource::TopLevel("description"),
        emitted: Some("description"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::Const {
            field: "mode",
            value: "subagent",
        },
        emitted: Some("mode"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TopLevel("model"),
        emitted: Some("model"),
        transform: false,
    },
];

// ADR-0015 §3: opencode has no background-agent key, so `is_background` drops by design.
const OPENCODE_SUBAGENT_OMITTED: &[OmittedField] = &[OmittedField {
    key: "is_background",
    source: "https://opencode.ai/docs/agents/",
    checked_on: "2026-12-10",
}];

// opencode skills share the Claude YAML-frontmatter field shape; subagents have their own map.
const fn opencode_kinds() -> KindCapabilitiesTable {
    KindCapabilitiesTable([
        drop_cell(ArtifactKind::Instruction),
        // 1 Skill
        KindCapabilities {
            kind: ArtifactKind::Skill,
            disposition: Disposition::Native,
            layout: Layout {
                path_template: ".opencode/skills/{name}/SKILL.md",
                merge: false,
            },
            format: SerFormat::YamlFrontmatterMarkdown,
            frontmatter_dialect: Some(FrontmatterDialect::YamlDashes),
            field_map: FieldMap(CLAUDE_SKILL_FIELDS),
            budget: None,
            omitted_on_purpose: &[],
            plugin: PluginCell::INLINE,
        },
        // 2 Subagent
        KindCapabilities {
            kind: ArtifactKind::Subagent,
            disposition: Disposition::Native,
            layout: Layout {
                path_template: ".opencode/agent/{name}.md",
                merge: false,
            },
            format: SerFormat::YamlFrontmatterMarkdown,
            frontmatter_dialect: Some(FrontmatterDialect::YamlDashes),
            field_map: FieldMap(OPENCODE_SUBAGENT_FIELDS),
            budget: None,
            omitted_on_purpose: OPENCODE_SUBAGENT_OMITTED,
            plugin: PluginCell::INLINE,
        },
        drop_cell(ArtifactKind::Command),
        drop_cell(ArtifactKind::McpServer),
        drop_cell(ArtifactKind::Settings),
        drop_cell(ArtifactKind::Plugin),
        drop_cell(ArtifactKind::Hook),
        drop_cell(ArtifactKind::Ignore),
    ])
}

const OPENCODE_OPERATIONS: OperationProfile = OperationProfile {
    tools: NativeTools {
        read_file: Some("read"),
        search_text: Some("grep"),
        edit_file: Some("edit"),
        shell: Some("shell"),
        web_search: None,
        web_fetch: Some("webfetch"),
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

const OPENCODE_MODELS: ModelRules = ModelRules {
    names: ModelNames::ProviderPath,
    reads_role_model: true,
    writes_inherit: false,
    flagship: None,
    effort: None,
};

pub const OPENCODE: HostCapabilities = HostCapabilities {
    id: "opencode",
    display_name: "opencode",
    init_default: false,
    implicit_target: true,
    supports_tool_allowlist: false,
    supports_per_skill_model: false,
    // No documented mechanism for bundling/loading skill-sibling files on opencode's side.
    supports_assets: false,
    supports_slash_commands: false,
    supports_mcp: true,
    supports_subagents: true,
    subagent_tool: Some("Task"),
    agent_layout: AgentLayout::OpencodeAgents,
    // opencode agents use a per-tool `permission` map, not a tools allowlist or readonly flag.
    agent_supports_tools: false,
    agent_supports_readonly: false,
    permission_model: PermissionModel::Implicit,
    ask_user_syntax: "Use the question tool to ask the user and wait for their selection.",
    ask_user_support: AskUserSupport::Structured,
    ask_user_primitive: Some("question"),
    // Available to subagents subject to the `question` permission (docs flag only todowrite
    // as subagent-disabled); asking subagents should emit `permission.question: allow`.
    ask_user_in_subagents: true,
    max_skill_tokens: None,
    tokenizer: Tokenizer::Cl100kBase,
    skill_layout: SkillLayout::OpencodeSkill,
    frontmatter_dialect: FrontmatterDialect::YamlDashes,
    kinds: opencode_kinds(),
    package: Some(PackageSpec::new(None, None, None, false)),
    hook_dialect: None,
    operations: OPENCODE_OPERATIONS,
    models: Some(OPENCODE_MODELS),
};
