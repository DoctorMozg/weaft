//! Replay-only adapters for portable command hooks (ADR-0038).

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const CODEX_WRAPPER: &str = include_str!("portable_hooks/codex-post-tool.json");
const CODEX_COMMAND_TIMEOUT: Duration = Duration::from_secs(600);

/// Determines whether the wrapper is being generated for replay or a distributable package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteMode {
    Replay,
    Package,
}

/// Explicit selection of the adapter, handler, and maximum runtime for an event.
pub struct AdapterRequest<'a> {
    pub mode: RouteMode,
    pub host: &'a str,
    pub matchers: &'a [&'a str],
    pub handler: &'a str,
    pub timeout: Duration,
}

/// Portable event identity, independent of similarly timed host events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    SessionStart,
    SessionEnd,
    BeforePrompt,
    BeforeTool,
    AfterTool,
    AfterFileChange,
    AfterQuestion,
    BeforeCompact,
    AfterCompact,
    AgentStart,
    AgentStop,
    TurnEnd,
}

impl HookEvent {
    pub fn name(self) -> &'static str {
        match self {
            Self::SessionStart => "session_start",
            Self::SessionEnd => "session_end",
            Self::BeforePrompt => "before_prompt",
            Self::BeforeTool => "before_tool",
            Self::AfterTool => "after_tool",
            Self::AfterFileChange => "after_file_change",
            Self::AfterQuestion => "after_question",
            Self::BeforeCompact => "before_compact",
            Self::AfterCompact => "after_compact",
            Self::AgentStart => "agent_start",
            Self::AgentStop => "agent_stop",
            Self::TurnEnd => "turn_end",
        }
    }
}

/// Action to take when evidence for the requested host event is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventPolicy {
    Error,
    Warn,
    Drop,
    Replace(HookEvent),
}

pub enum EventSelection {
    Selected(ReplayAdapter),
    Warning(String),
    Dropped,
    Replaced {
        adapter: ReplayAdapter,
        diagnostic: String,
    },
}

/// Outcome evidence supplied by the replay harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchOutcome {
    Succeeded,
    Failed,
    Unknown,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HookFailure {
    HandlerFailed(String),
    TimedOut,
    InvalidResponse,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PathFailure {
    pub path: String,
    pub kind: HookFailure,
}

#[derive(Debug)]
pub struct ReplayResult {
    pub native_response: Value,
    pub failures: Vec<PathFailure>,
}

pub struct ReplayAdapter {
    wrapper: Value,
    rendered: String,
    timeout: Duration,
}

/// Select an evidenced adapter and apply the explicit policy on unavailable events.
pub fn select_event(
    request: &AdapterRequest<'_>,
    event: HookEvent,
    policy: EventPolicy,
) -> Result<EventSelection, String> {
    let Err(reason) = check_event_evidence(request, event) else {
        return render_codex_after_file_change(request).map(EventSelection::Selected);
    };
    match policy {
        EventPolicy::Error => Err(reason),
        EventPolicy::Warn => Ok(EventSelection::Warning(reason)),
        EventPolicy::Drop => Ok(EventSelection::Dropped),
        EventPolicy::Replace(replacement) => {
            let change = format!("{} {} → {}", request.host, event.name(), replacement.name());
            check_event_evidence(request, replacement)
                .map_err(|reason| format!("cannot replace {change}: {reason}"))?;
            Ok(EventSelection::Replaced {
                adapter: render_codex_after_file_change(request)
                    .map_err(|reason| format!("cannot replace {change}: {reason}"))?,
                diagnostic: format!("replaced {change}: {reason}"),
            })
        },
    }
}

/// Render a deterministic wrapper descriptor. Distribution requires pinned host verification.
pub fn render_after_file_change(request: &AdapterRequest<'_>) -> Result<ReplayAdapter, String> {
    check_event_evidence(request, HookEvent::AfterFileChange)?;
    render_codex_after_file_change(request)
}

fn check_event_evidence(request: &AdapterRequest<'_>, event: HookEvent) -> Result<(), String> {
    if request.mode == RouteMode::Package {
        return Err(format!(
            "{} {} requires pinned host evidence before packaging",
            request.host,
            event.name()
        ));
    }
    if request.host != "codex" || event != HookEvent::AfterFileChange {
        return Err(format!(
            "{} {} has no replay adapter",
            request.host,
            event.name()
        ));
    }
    Ok(())
}

fn render_codex_after_file_change(request: &AdapterRequest<'_>) -> Result<ReplayAdapter, String> {
    if request.matchers.is_empty()
        || request
            .matchers
            .iter()
            .any(|matcher| !matches!(*matcher, "apply_patch" | "Edit" | "Write"))
    {
        return Err(format!(
            "after_file_change requires exact apply_patch matcher aliases, got {:?}",
            request.matchers
        ));
    }
    if request.handler.trim().is_empty() {
        return Err("after_file_change requires an explicit handler".to_owned());
    }
    let timeout = request.timeout;
    if timeout.as_millis() == 0
        || timeout >= CODEX_COMMAND_TIMEOUT
        || timeout.subsec_nanos() % 1_000_000 != 0
    {
        return Err(format!(
            "after_file_change timeout {timeout:?} must be in whole milliseconds and below the Codex command timeout"
        ));
    }

    let mut wrapper: Value =
        serde_json::from_str(CODEX_WRAPPER).expect("bundled Codex hook template is valid JSON");
    wrapper["handler"] = json!(request.handler);
    wrapper["timeout_ms"] = json!(timeout.as_millis());
    let rendered = wrapper.to_string();
    Ok(ReplayAdapter {
        wrapper,
        rendered,
        timeout,
    })
}

impl ReplayAdapter {
    /// The rendered wrapper is data passed to the replay runner.
    pub fn wrapper_json(&self) -> &str {
        &self.rendered
    }

    /// Replay a single observed patch event using the versioned JSON handler input and output.
    /// The runner must enforce the remaining deadline supplied for each handler call.
    pub fn replay(
        &self,
        workspace: &Path,
        native: &Value,
        outcome: PatchOutcome,
        mut invoke: impl FnMut(&Value, Duration) -> Result<Value, HookFailure>,
    ) -> Result<ReplayResult, String> {
        let started = Instant::now();
        if native["hook_event_name"] != self.wrapper["native_event"]
            || native["tool_name"] != self.wrapper["matcher"]
        {
            return Err("expected a Codex PostToolUse event for apply_patch".to_owned());
        }
        let mut result = ReplayResult {
            native_response: json!({}),
            failures: Vec::new(),
        };
        match outcome {
            PatchOutcome::Succeeded => {},
            PatchOutcome::Failed => return Ok(result),
            PatchOutcome::Unknown => {
                return Err("apply_patch success could not be established".to_owned());
            },
        }
        let mut contexts = Vec::new();
        for path in codex_event_destinations(workspace, native)? {
            let input = json!({
                "version": self.wrapper["version"],
                "event": self.wrapper["event"],
                "handler": self.wrapper["handler"],
                "session_id": native["session_id"],
                "tool_use_id": native["tool_use_id"],
                "path": path,
            });
            let remaining = self.timeout.saturating_sub(started.elapsed());
            let outcome = if remaining.is_zero() {
                Err(HookFailure::TimedOut)
            } else {
                let output = invoke(&input, remaining);
                if started.elapsed() >= self.timeout {
                    Err(HookFailure::TimedOut)
                } else {
                    output.and_then(|output| read_context(&output, &self.wrapper["version"]))
                }
            };
            match outcome {
                Ok(Some(context)) if !context.is_empty() => contexts.push(context),
                Ok(_) => {},
                Err(kind) => result.failures.push(PathFailure { path, kind }),
            }
        }
        if !contexts.is_empty() {
            result.native_response = json!({"hookSpecificOutput": {
                "hookEventName": self.wrapper["native_event"],
                "additionalContext": contexts.join("\n\n"),
            }});
        }
        Ok(result)
    }
}

fn codex_event_destinations(workspace: &Path, native: &Value) -> Result<Vec<String>, String> {
    for field in ["session_id", "tool_use_id"] {
        if native[field].as_str().is_none_or(str::is_empty) {
            return Err(format!("apply_patch event requires a nonempty {field}"));
        }
    }
    let patch = native["tool_input"]["command"]
        .as_str()
        .ok_or("apply_patch event requires tool_input.command text")?;
    let cwd = native["cwd"]
        .as_str()
        .map(Path::new)
        .filter(|cwd| cwd.is_absolute())
        .ok_or("apply_patch event requires an absolute cwd")?;
    markdown_destinations(workspace, cwd, &patch_destinations(patch)?)
}

fn read_context(output: &Value, version: &Value) -> Result<Option<String>, HookFailure> {
    if output["version"] != *version {
        return Err(HookFailure::InvalidResponse);
    }
    match &output["context"] {
        Value::Null => Ok(None),
        Value::String(context) => Ok(Some(context.clone())),
        _ => Err(HookFailure::InvalidResponse),
    }
}

#[derive(Clone, Copy)]
enum Edit<'a> {
    Add(&'a str),
    Update(&'a str),
    Delete,
}

fn patch_destinations(command: &str) -> Result<Vec<&str>, String> {
    let mut lines = command.lines();
    if lines.next() != Some("*** Begin Patch") {
        return Err("apply_patch is missing its opening marker".to_owned());
    }
    let mut edit = None;
    let mut destinations = Vec::new();
    while let Some(line) = lines.next() {
        let next = if let Some(path) = line.strip_prefix("*** Add File: ") {
            Edit::Add(validate_patch_path(path)?)
        } else if let Some(path) = line.strip_prefix("*** Update File: ") {
            let path = validate_patch_path(path)?;
            let path = lines
                .clone()
                .next()
                .and_then(|line| line.strip_prefix("*** Move to: "))
                .map(|destination| {
                    lines.next();
                    validate_patch_path(destination)
                })
                .transpose()?
                .unwrap_or(path);
            Edit::Update(path)
        } else if let Some(path) = line.strip_prefix("*** Delete File: ") {
            validate_patch_path(path)?;
            Edit::Delete
        } else if line == "*** End Patch" && lines.next().is_none() && edit.is_some() {
            push_destination(&mut destinations, edit);
            return Ok(destinations);
        } else if match edit {
            Some(Edit::Add(_)) => line.starts_with('+'),
            Some(Edit::Update(_)) => {
                line.starts_with(['+', '-', ' '])
                    || line == "@@"
                    || line.starts_with("@@ ")
                    || line == "*** End of File"
            },
            _ => false,
        } {
            continue;
        } else {
            return Err(format!("unexpected apply_patch line: {line:?}"));
        };
        push_destination(&mut destinations, edit.replace(next));
    }
    Err("apply_patch is missing its closing marker".to_owned())
}

fn push_destination<'a>(destinations: &mut Vec<&'a str>, edit: Option<Edit<'a>>) {
    if let Some(Edit::Add(path) | Edit::Update(path)) = edit {
        destinations.push(path);
    }
}

fn validate_patch_path(path: &str) -> Result<&str, String> {
    if path.trim().is_empty() || path.contains('\0') {
        return Err(format!("invalid apply_patch path {path:?}"));
    }
    Ok(path)
}

fn markdown_destinations(
    workspace: &Path,
    cwd: &Path,
    paths: &[&str],
) -> Result<Vec<String>, String> {
    let workspace = workspace
        .canonicalize()
        .map_err(|err| format!("could not resolve workspace {}: {err}", workspace.display()))?;
    if !workspace.is_dir() {
        return Err(format!(
            "workspace {} is not a directory",
            workspace.display()
        ));
    }
    let cwd = cwd
        .canonicalize()
        .map_err(|err| format!("could not resolve hook cwd {}: {err}", cwd.display()))?;
    if !cwd.is_dir() || !cwd.starts_with(&workspace) {
        return Err(format!(
            "hook cwd {} is outside its workspace",
            cwd.display()
        ));
    }
    let mut seen = HashSet::new();
    let mut destinations = Vec::new();
    for path in paths {
        let destination = cwd.join(path);
        if !lexical_path(&destination).starts_with(&workspace) || !is_markdown(&destination) {
            continue;
        }
        let resolved = destination
            .canonicalize()
            .map_err(|err| format!("could not resolve edited path {path:?}: {err}"))?;
        let Ok(relative) = resolved.strip_prefix(&workspace) else {
            continue;
        };
        if !resolved.is_file() || !is_markdown(relative) {
            continue;
        }
        let components = relative
            .iter()
            .map(|part| part.to_str().ok_or("edited path must be UTF-8"))
            .collect::<Result<Vec<_>, _>>()?;
        let normalized = components.join("/");
        if seen.insert(normalized.clone()) {
            destinations.push(normalized);
        }
    }
    Ok(destinations)
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

fn lexical_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {},
            Component::ParentDir => {
                normalized.pop();
            },
            _ => normalized.push(component),
        }
    }
    normalized
}
