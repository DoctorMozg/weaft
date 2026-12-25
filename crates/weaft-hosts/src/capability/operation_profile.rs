//! What a host calls its tools, where it keeps its files, and which operations it covers (ADR-0048).

/// Per-host answers for the portable operations of ADR-0038.
///
/// Neither this type nor its slots have a `Default`: a new host must answer each one.
#[derive(Debug, Clone, Copy)]
pub struct OperationProfile {
    pub tools: NativeTools,
    /// Names for prose where they differ from the callable tool, by operation.
    pub tool_labels: &'static [(&'static str, &'static str)],
    pub locations: Locations,
    /// Lifecycle calls, such as `parallel` or `wait`, the host covers outside a subagent.
    pub adapted_agent_calls: &'static [&'static str],
    /// Session events the host documents and weaft hasn't verified.
    pub unverified_events: &'static [&'static str],
}

impl OperationProfile {
    /// The name prose uses for `operation`, where the host has one apart from its callable tool.
    pub fn tool_label(&self, operation: &str) -> Option<&'static str> {
        self.tool_labels
            .iter()
            .find(|(name, _)| *name == operation)
            .map(|&(_, label)| label)
    }
}

/// The host's own name for each tool operation; `None` where it documents no such tool.
#[derive(Debug, Clone, Copy)]
pub struct NativeTools {
    pub read_file: Option<&'static str>,
    pub search_text: Option<&'static str>,
    pub edit_file: Option<&'static str>,
    pub shell: Option<&'static str>,
    pub web_search: Option<&'static str>,
    pub web_fetch: Option<&'static str>,
    pub send_message: Option<&'static str>,
    pub tool_search: Option<&'static str>,
    pub task_create: Option<&'static str>,
    /// Filling this promises worktree isolation that behaves as `ops.j2` describes for Claude Code.
    pub delegate_worktree: Option<&'static str>,
    /// A delegation call that needs a prepared prompt, so `delegate` counts as adapted.
    pub spawn_agent: Option<&'static str>,
}

impl NativeTools {
    /// The tool for an operation. `spawn_agent` has no operation of its own.
    pub(crate) fn get(&self, operation: &str) -> Option<&'static str> {
        match operation {
            "read_file" => self.read_file,
            "search_text" => self.search_text,
            "edit_file" => self.edit_file,
            "shell" => self.shell,
            "web_search" => self.web_search,
            "web_fetch" => self.web_fetch,
            "send_message" => self.send_message,
            "tool_search" => self.tool_search,
            "task_create" => self.task_create,
            "delegate_worktree" => self.delegate_worktree,
            _ => None,
        }
    }
}

/// Host paths by location and scope, distinct from the compiler's output layouts.
#[derive(Debug, Clone, Copy)]
pub struct Locations {
    pub plugin_root_runtime: Option<&'static str>,
    pub skill_dir_runtime: Option<&'static str>,
    pub instructions_path_project: Option<&'static str>,
    pub instructions_path_user: Option<&'static str>,
    pub rules_dir_project: Option<&'static str>,
    pub skills_dir_project: Option<&'static str>,
    pub memory_dir_project: Option<&'static str>,
}

impl Locations {
    pub(crate) fn get(&self, name: &str, scope: &str) -> Option<&'static str> {
        match (name, scope) {
            ("plugin_root", "runtime") => self.plugin_root_runtime,
            ("skill_dir", "runtime") => self.skill_dir_runtime,
            ("instructions_path", "project") => self.instructions_path_project,
            ("instructions_path", "user") => self.instructions_path_user,
            ("rules_dir", "project") => self.rules_dir_project,
            ("skills_dir", "project") => self.skills_dir_project,
            ("memory_dir", "project") => self.memory_dir_project,
            _ => None,
        }
    }
}
