//! Project-wide template imports declared once in `weaft.yaml` (ADR-0043).
//!
//! Each entry names a module, either the built-in `weaft/ops.j2` or a project fragment, and
//! the macros it binds as bare names in every prose body.

mod bind;
mod closure;
mod resolve;
mod validate;

use serde::{Deserialize, Serialize};

pub(crate) use bind::{prelude, register};
pub(crate) use closure::fragment_closure;
pub(crate) use resolve::{
    OPERATIONS_PRELUDE, calls_public_operation, register_operations, resolve_calls,
};
pub(crate) use validate::check;

/// One `template_imports` entry: bind `names` from the module at `from`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateImport {
    pub from: String,
    pub names: Vec<String>,
}

/// The built-in operations module.
pub const OPS_MODULE: &str = "weaft/ops.j2";

/// The importable names of `weaft/ops.j2`, sorted.
pub const OPS_PUBLIC: &[&str] = &[
    "approve_plan",
    "arguments",
    "ask_many",
    "asset_path",
    "available",
    "background",
    "cancel_agent",
    "checkpoint",
    "choose",
    "confirm",
    "delegate",
    "discover_tool",
    "enter_plan_mode",
    "handoff",
    "instructions_path",
    "invoke_command",
    "invoke_skill",
    "launch_mode",
    "mcp_tool",
    "memory_dir",
    "model",
    "model_tier",
    "notify",
    "parallel",
    "plan",
    "plugin_manifest",
    "plugin_root",
    "read_asset",
    "read_companion",
    "readonly",
    "reasoning_effort",
    "remember",
    "require_approval",
    "require_mcp",
    "require_tool",
    "restore_context",
    "restrict_tools",
    "resume_agent",
    "rules_dir",
    "run_script",
    "save_context",
    "send_message",
    "skill_dir",
    "skill_path",
    "skills_dir",
    "summarize_context",
    "supports",
    "task_blocked",
    "task_create",
    "task_done",
    "task_get",
    "task_list",
    "task_start",
    "task_stop",
    "task_update",
    "tool",
    "tool_label",
    "wait",
];

/// The module's other top-level exports; validation rejects them by their private or reserved names.
#[cfg(test)]
pub(crate) const OPS_PRIVATE: &[&str] = &["_approval", "_lifecycle", "ask", "dispatch"];

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
