//! Host capability matrix: one static [`HostCapabilities`] per host, exposed to templates as
//! `{{ host.* }}` so a single source renders differently per target.

mod cells;
mod features;
mod fields;
mod hosts;
mod layout;
mod model_rules;
mod operation_profile;
mod plugin_scope;
mod registry;

pub use cells::{KindCapabilities, KindCapabilitiesTable};
pub use features::{AgentLayout, AskUserSupport, FrontmatterDialect, PermissionModel, SkillLayout};
pub use fields::{
    DatedList, FIELD_DEFAULTS, FieldDefault, FieldMap, FieldRule, FieldSource, FlagEmit,
    OVERRIDE_FIRST, OmittedField, OverrideFirst, PROJECT_ONLY_FIELDS, ProjectOnlyField,
    TOP_LEVEL_FALLBACKS, TopLevelFallback, canonical_for_top_level_fallback, field_default,
    is_project_only_field, reads_override_first, top_level_fallback_keys, top_level_fallbacks,
};
pub use hosts::{
    AGENTS_MD, ANTIGRAVITY, CLAUDE_CODE, CLAUDE_MEMORY_SCOPES, CLAUDE_MEMORY_TOOLS,
    CLAUDE_NON_WRITING_TOOLS, CLAUDE_PERMISSION_MODES, CLAUDE_SKILL_CONTEXTS, CLAUDE_WRITE_TOOLS,
    CODEX, CURSOR, OPENCODE, PI, PI_SUBAGENTS, PI_SUBAGENTS_VERSION,
};
pub use layout::{Disposition, Layout};
pub use model_rules::{EffortRules, EffortValues, ModelNames, ModelRules};
pub use operation_profile::{Locations, NativeTools, OperationProfile};
pub use plugin_scope::{PackageSpec, PluginCell, PluginDisposition};
pub use registry::{all, by_id, init_default_ids, known_ids};

use serde::Serialize;

use crate::hooks::HookDialect;
use crate::tokens::Tokenizer;

/// Static description of a single compilation target / host runtime.
#[derive(Debug, Clone, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "capability matrix: each bool is an independent host feature flag, not a state enum"
)]
pub struct HostCapabilities {
    /// Stable identifier, e.g. `"claude-code"`.
    pub id: &'static str,
    /// Human-readable name, e.g. `"Claude Code"`.
    pub display_name: &'static str,
    /// Whether `weaft init` scaffolds this host by default.
    pub init_default: bool,
    /// Whether a project with no `targets.supported` list builds this host (ADR-0019).
    #[serde(skip)]
    pub implicit_target: bool,

    /// Does the host support a tool allowlist in skill frontmatter?
    pub supports_tool_allowlist: bool,
    /// Does the host support a per-skill model preference?
    pub supports_per_skill_model: bool,
    /// Can the skill bundle binary/markdown assets alongside it?
    pub supports_assets: bool,
    /// Can the host invoke skills as slash commands?
    pub supports_slash_commands: bool,
    /// Does the host speak MCP?
    pub supports_mcp: bool,

    /// Does the host support standalone subagent definitions?
    pub supports_subagents: bool,
    /// Name of the dispatch primitive the LLM references in prose, e.g. `"Task"` or `"Agent"`.
    pub subagent_tool: Option<&'static str>,
    /// Where compiled subagent files land for this host.
    pub agent_layout: AgentLayout,
    /// Does the subagent frontmatter carry a tool allowlist (`tools:`)?
    pub agent_supports_tools: bool,
    /// Does the subagent frontmatter carry a `readonly:` flag (Cursor-style)?
    pub agent_supports_readonly: bool,

    pub permission_model: PermissionModel,
    /// How to ask the user, emitted into the body; the `ask` macro's prose fallback.
    pub ask_user_syntax: &'static str,
    /// How the host can ask the user a *structured* clarifying question.
    pub ask_user_support: AskUserSupport,
    /// Runtime tool name the rendered guidance should reference (e.g. `"AskUserQuestion"`).
    /// `None` when the host has no named, author-referenceable question tool.
    pub ask_user_primitive: Option<&'static str>,
    /// Whether that primitive works inside a subagent (Claude filters `AskUserQuestion` out).
    pub ask_user_in_subagents: bool,

    /// Soft token budget, a weaft heuristic and not a host limit. `None` = unbounded.
    pub max_skill_tokens: Option<usize>,
    pub tokenizer: Tokenizer,

    pub skill_layout: SkillLayout,
    pub frontmatter_dialect: FrontmatterDialect,

    /// Per-`(host, kind)` cells; every host fills all nine. Not serialized, because templates
    /// reach kind-scoped facts through a projection.
    #[serde(skip)]
    pub kinds: KindCapabilitiesTable,

    /// Plugin-package manifest and marketplace index paths (ADR-0013 item 2); not serialized.
    #[serde(skip)]
    pub package: Option<PackageSpec>,

    /// Hook dialect for `hooks/hooks.json` translation (ADR-0027 D6); `None` without hook
    /// support. Not serialized.
    #[serde(skip)]
    pub hook_dialect: Option<&'static HookDialect>,

    /// Tool names, locations and operation support (ADR-0048). Not serialized: templates reach
    /// them through the portable operations.
    #[serde(skip)]
    pub operations: OperationProfile,

    /// Subagent model rules (ADR-0048); `None` where weaft can't set a subagent's model. Not
    /// serialized.
    #[serde(skip)]
    pub models: Option<ModelRules>,
}
