//! Claude Code host data. Docs: <https://code.claude.com/docs/en/skills> (checked 2026-05).

mod command;

use crate::capability::cells::{
    drop_cell, json_singleton_cell, merged_markdown_cell, package_hook_cell, skill_token_budget,
};
use crate::capability::{
    AgentLayout, AskUserSupport, DatedList, Disposition, EffortRules, EffortValues, FieldMap,
    FieldRule, FieldSource, FlagEmit, FrontmatterDialect, HostCapabilities, KindCapabilities,
    KindCapabilitiesTable, Layout, Locations, ModelNames, ModelRules, NativeTools,
    OperationProfile, PackageSpec, PermissionModel, PluginCell, SkillLayout,
};
use crate::hooks::CLAUDE_CODE_HOOKS;
use crate::kind::ArtifactKind;
use crate::serfmt::SerFormat;
use crate::tokens::Tokenizer;

/// ADR-0032: the Claude Code skill cell forks the shared map and appends its native fields.
const CLAUDE_CODE_SKILL_FIELDS: &[FieldRule] = &[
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
        canonical: FieldSource::TargetOverride("allowed_tools"),
        emitted: Some("allowed-tools"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("model"),
        emitted: Some("model"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("argument_hint"),
        emitted: Some("argument-hint"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("disable_model_invocation"),
        emitted: Some("disable-model-invocation"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("user_invocable"),
        emitted: Some("user-invocable"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("disallowed_tools"),
        emitted: Some("disallowed-tools"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("paths"),
        emitted: Some("paths"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("hooks"),
        emitted: Some("hooks"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("context"),
        emitted: Some("context"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("agent"),
        emitted: Some("agent"),
        transform: false,
    },
];

const CLAUDE_SUBAGENT_FIELDS: &[FieldRule] = &[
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
        canonical: FieldSource::TopLevel("tools"),
        emitted: Some("tools"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TopLevel("model"),
        emitted: Some("model"),
        transform: false,
    },
    // ADR-0015 §2: Claude has no readonly key, so `readonly: true` denies the write tools.
    FieldRule {
        canonical: FieldSource::TopLevelFlag {
            key: "readonly",
            emit: FlagEmit::List(CLAUDE_WRITE_TOOLS.items),
        },
        emitted: Some("disallowedTools"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TopLevelFlag {
            key: "is_background",
            emit: FlagEmit::Bool(true),
        },
        emitted: Some("background"),
        transform: false,
    },
    // ADR-0032 §3: the effective `targets.claude-code.effort` wins over the top-level `effort`.
    FieldRule {
        canonical: FieldSource::TopLevel("effort"),
        emitted: Some("effort"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("max_turns"),
        emitted: Some("maxTurns"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("color"),
        emitted: Some("color"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("omit_claude_md"),
        emitted: Some("omitClaudeMd"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("memory"),
        emitted: Some("memory"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("isolation"),
        emitted: Some("isolation"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("disallowed_tools"),
        emitted: Some("disallowedTools"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("hooks"),
        emitted: Some("hooks"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("permission_mode"),
        emitted: Some("permissionMode"),
        transform: false,
    },
];

/// Claude tools that write files, denied for a `readonly: true` subagent (ADR-0015 §2).
pub const CLAUDE_WRITE_TOOLS: DatedList = DatedList {
    items: &["Write", "Edit", "NotebookEdit"],
    source: "https://code.claude.com/docs/en/sub-agents",
    checked_on: "2026-12-10",
};

/// Claude tools whose documented behavior is non-writing (ADR-0015 §2).
pub const CLAUDE_NON_WRITING_TOOLS: DatedList = DatedList {
    items: &["Read", "Grep", "Glob", "WebFetch", "WebSearch"],
    source: "https://code.claude.com/docs/en/sub-agents",
    checked_on: "2026-12-10",
};

/// Claude tools automatically added when a subagent enables `memory` (ADR-0049).
pub const CLAUDE_MEMORY_TOOLS: DatedList = DatedList {
    items: &["Read", "Write", "Edit"],
    source: "https://code.claude.com/docs/en/sub-agents#enable-persistent-memory",
    checked_on: "2026-12-26",
};

/// Documented Claude subagent `memory` scopes (ADR-0049).
pub const CLAUDE_MEMORY_SCOPES: DatedList = DatedList {
    items: &["user", "project", "local"],
    source: "https://code.claude.com/docs/en/sub-agents#enable-persistent-memory",
    checked_on: "2026-12-26",
};

/// Documented Claude subagent `permissionMode` values (ADR-0049).
pub const CLAUDE_PERMISSION_MODES: DatedList = DatedList {
    items: &[
        "default",
        "acceptEdits",
        "auto",
        "dontAsk",
        "bypassPermissions",
        "plan",
        "manual",
    ],
    source: "https://code.claude.com/docs/en/sub-agents",
    checked_on: "2026-12-26",
};

/// Documented Claude skill `context` values (ADR-0049).
pub const CLAUDE_SKILL_CONTEXTS: DatedList = DatedList {
    items: &["fork"],
    source: "https://code.claude.com/docs/en/skills#frontmatter-reference",
    checked_on: "2026-12-26",
};

const fn claude_code_kinds() -> KindCapabilitiesTable {
    KindCapabilitiesTable([
        // 0 Instruction
        merged_markdown_cell(ArtifactKind::Instruction, "CLAUDE.md", None),
        // 1 Skill
        KindCapabilities {
            kind: ArtifactKind::Skill,
            disposition: Disposition::Native,
            layout: Layout {
                path_template: "skills/{name}/SKILL.md",
                merge: false,
            },
            format: SerFormat::YamlFrontmatterMarkdown,
            frontmatter_dialect: Some(FrontmatterDialect::YamlDashes),
            field_map: FieldMap(CLAUDE_CODE_SKILL_FIELDS),
            budget: Some(skill_token_budget(8000)),
            omitted_on_purpose: &[],
            plugin: PluginCell::native("skills/{name}/SKILL.md", true),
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
            field_map: FieldMap(CLAUDE_SUBAGENT_FIELDS),
            budget: None,
            omitted_on_purpose: &[],
            plugin: PluginCell::native("agents/{name}.md", true),
        },
        // 3 Command
        command::CELL,
        // 4 McpServer: one `mcpServers` document at the repo root `.mcp.json`, not under `.claude/`.
        json_singleton_cell(
            ArtifactKind::McpServer,
            ".mcp.json",
            false,
            PluginCell::native(".mcp.json", true),
        ),
        // 5 Settings — single JSON document.
        json_singleton_cell(
            ArtifactKind::Settings,
            ".claude/settings.json",
            false,
            PluginCell::PROJECT,
        ),
        // 6 Plugin
        drop_cell(ArtifactKind::Plugin),
        // 7 Hook
        package_hook_cell(),
        // 8 Ignore
        drop_cell(ArtifactKind::Ignore),
    ])
}

const CLAUDE_CODE_OPERATIONS: OperationProfile = OperationProfile {
    tools: NativeTools {
        read_file: Some("Read"),
        search_text: Some("Grep"),
        edit_file: Some("Edit"),
        shell: Some("Bash"),
        web_search: Some("WebSearch"),
        web_fetch: Some("WebFetch"),
        send_message: Some("SendMessage"),
        tool_search: Some("ToolSearch"),
        task_create: Some("TaskCreate"),
        delegate_worktree: Some("Agent"),
        spawn_agent: None,
    },
    tool_labels: &[],
    locations: Locations {
        plugin_root_runtime: Some("${CLAUDE_PLUGIN_ROOT}"),
        skill_dir_runtime: Some("${CLAUDE_SKILL_DIR}"),
        instructions_path_project: Some("CLAUDE.md"),
        instructions_path_user: Some("~/.claude/CLAUDE.md"),
        rules_dir_project: Some(".claude/rules"),
        skills_dir_project: Some(".claude/skills"),
        memory_dir_project: Some(".claude/agent-memory"),
    },
    adapted_agent_calls: &[],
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

const CLAUDE_CODE_MODELS: ModelRules = ModelRules {
    names: ModelNames::Any,
    reads_role_model: true,
    writes_inherit: true,
    flagship: Some("fable"),
    effort: Some(EffortRules {
        field: "effort",
        values: EffortValues::Listed(&["low", "medium", "high", "xhigh", "max"]),
        reads_legacy_field: true,
    }),
};

pub const CLAUDE_CODE: HostCapabilities = HostCapabilities {
    id: "claude-code",
    display_name: "Claude Code",
    init_default: true,
    implicit_target: true,
    supports_tool_allowlist: true,
    supports_per_skill_model: true,
    supports_assets: true,
    supports_slash_commands: true,
    supports_mcp: true,
    supports_subagents: true,
    subagent_tool: Some("Task"),
    agent_layout: AgentLayout::ClaudeAgents,
    agent_supports_tools: true,
    agent_supports_readonly: false,
    permission_model: PermissionModel::Explicit,
    ask_user_syntax: "Pause and ask the user explicitly in chat before proceeding.",
    ask_user_support: AskUserSupport::Structured,
    ask_user_primitive: Some("AskUserQuestion"),
    ask_user_in_subagents: false,
    max_skill_tokens: Some(8000),
    tokenizer: Tokenizer::Cl100kBase,
    skill_layout: SkillLayout::ClaudeStyle,
    frontmatter_dialect: FrontmatterDialect::YamlDashes,
    kinds: claude_code_kinds(),
    package: Some(PackageSpec {
        workflows: true,
        ..PackageSpec::new(
            Some(".claude-plugin/plugin.json"),
            Some(".claude-plugin/marketplace.json"),
            Some(".claude-plugin/icon.{ext}"),
            true,
        )
        .with_discovery_paths(&[
            "SKILL.md",
            "workflows",
            "monitors",
            "output-styles",
            "themes",
            "bin",
            ".lsp.json",
            "settings.json",
        ])
    }),
    hook_dialect: Some(&CLAUDE_CODE_HOOKS),
    operations: CLAUDE_CODE_OPERATIONS,
    models: Some(CLAUDE_CODE_MODELS),
};
