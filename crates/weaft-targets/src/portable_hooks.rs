//! Portable command hooks and packaged Claude compatibility adapter (ADRs 0038 and 0042).

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Bundled in each plugin that opts into command adaptation.
pub const COMMAND_ADAPTER: &[u8] = include_bytes!("portable_hooks/adapter.py");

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

/// Candidate command hook destination and adapter matcher.
pub(crate) fn command_route(
    mode: RouteMode,
    host: &str,
    event: &str,
    matcher: &str,
) -> Result<(&'static str, Option<&'static str>, String), String> {
    let route = match (host, event) {
        ("codex", "PostToolUse")
            if matcher
                .split('|')
                .all(|name| matches!(name, "Edit" | "Write")) =>
        {
            ("PostToolUse", Some("apply_patch"), "Edit|Write".into())
        },
        ("codex", "PostToolUse") if matches!(matcher, "" | "*") => {
            ("PostToolUse", None, "*".into())
        },
        ("codex", "SessionStart")
            if matches!(matcher, "" | "*")
                || matcher.split('|').all(|name| {
                    matches!(name, "startup" | "resume" | "clear" | "compact" | "fork")
                }) =>
        {
            ("SessionStart", None, matcher.into())
        },
        ("codex", "UserPromptSubmit") if matches!(matcher, "" | "*") => {
            ("UserPromptSubmit", None, "*".into())
        },
        ("antigravity", "PostToolUse") if matcher == "Edit" => {
            ("PostToolUse", Some("edit_file"), "Edit".into())
        },
        ("antigravity", "PostToolUse") if matcher == "Write" => {
            ("PostToolUse", Some("write_file"), "Write".into())
        },
        ("antigravity", "SessionStart")
            if matches!(matcher, "" | "*")
                || (matcher.split('|').any(|name| name == "startup")
                    && matcher.split('|').all(|name| {
                        matches!(name, "startup" | "resume" | "clear" | "compact" | "fork")
                    })) =>
        {
            ("SessionStart", None, matcher.into())
        },
        _ => {
            return Err(format!(
                "{host} {event} matcher {matcher:?} has no candidate adapter; use an explicit eligible route or `drop: true`"
            ));
        },
    };
    // Codex 0.179.0 was exercised with an isolated marketplace install and context round trip.
    if mode == RouteMode::Package && host != "codex" {
        return Err(format!(
            "{host} {event} requires pinned host evidence and sign-off before packaging"
        ));
    }
    Ok(route)
}

pub(crate) fn command_script(command: &str) -> Result<&str, String> {
    let rooted = command
        .strip_prefix(r#""${CLAUDE_PLUGIN_ROOT}"/"#)
        .or_else(|| command.strip_prefix("${CLAUDE_PLUGIN_ROOT}/"))
        .or_else(|| {
            command
                .strip_prefix(r#""${CLAUDE_PLUGIN_ROOT}/"#)
                .and_then(|rest| rest.strip_suffix('"'))
        });
    if let Some(path) = rooted.filter(|path| {
        path.starts_with("scripts/")
            && Path::new(path).extension().is_some_and(|ext| ext == "sh")
            && path.split('/').all(|part| {
                !matches!(part, "" | "." | "..")
                    && part.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
                    })
            })
    }) {
        return Ok(path);
    }
    Err(format!(
        "expected a direct plugin script command under scripts/, got {command:?}"
    ))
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

/// Render one replay route per handler in first declaration order.
/// Codex matcher aliases share a route and must agree on its timeout.
pub fn render_after_file_change_routes(
    requests: &[AdapterRequest<'_>],
) -> Result<Vec<ReplayAdapter>, String> {
    let mut timeouts = HashMap::new();
    let mut routes = Vec::new();
    for request in requests {
        let adapter = render_after_file_change(request)?;
        match timeouts.entry(request.handler) {
            Entry::Vacant(entry) => {
                entry.insert(request.timeout);
                routes.push(adapter);
            },
            Entry::Occupied(entry) if *entry.get() != request.timeout => {
                return Err(format!(
                    "overlapping {} {} route for handler {:?} has conflicting timeouts {:?} and {:?}",
                    request.host,
                    adapter.wrapper["matcher"],
                    request.handler,
                    entry.get(),
                    request.timeout
                ));
            },
            Entry::Occupied(_) => {},
        }
    }
    Ok(routes)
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

    /// Validate a recorded local Codex event before replay. The caller supplies the CLI version.
    pub fn replay_recorded(
        &self,
        workspace: &Path,
        version: &str,
        native: &Value,
        invoke: impl FnMut(&Value, Duration) -> Result<Value, HookFailure>,
    ) -> Result<ReplayResult, String> {
        if version != "0.177.4" || native["tool_target_is_remote"] != false {
            return Err(format!(
                "expected local Codex 0.177.4 patch evidence, received {version}"
            ));
        }
        let patch = native["tool_input"]["command"]
            .as_str()
            .ok_or("missing patch command")?;
        let response = native["tool_response"]
            .as_str()
            .ok_or("missing patch response")?;
        verify_response(response, &patch_edits(patch)?)?;
        self.replay(workspace, native, PatchOutcome::Succeeded, invoke)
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
    let paths = patch_edits(patch)?
        .into_iter()
        .filter_map(|edit| match edit {
            Edit::Add(file) | Edit::Update(file) => Some(file),
            Edit::Delete(_) => None,
        })
        .collect::<Vec<_>>();
    markdown_destinations(workspace, cwd, &paths)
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
    Delete(&'a str),
}

fn patch_edits(command: &str) -> Result<Vec<Edit<'_>>, String> {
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
            Edit::Delete(validate_patch_path(path)?)
        } else if line == "*** End Patch" && lines.next().is_none() && edit.is_some() {
            destinations.extend(edit);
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
        destinations.extend(edit.replace(next));
    }
    Err("apply_patch is missing its closing marker".to_owned())
}

fn verify_response(response: &str, edits: &[Edit<'_>]) -> Result<(), String> {
    let mut lines = response.lines();
    if lines.next() != Some("Exit code: 0")
        || !lines.next().is_some_and(|line| {
            line.strip_prefix("Wall time: ")
                .and_then(|value| value.strip_suffix(" seconds"))
                .and_then(|value| value.parse::<f64>().ok())
                .is_some_and(|seconds| seconds.is_finite() && seconds >= 0.0)
        })
        || lines.next() != Some("Output:")
        || lines.next() != Some("Success. Updated the following files:")
    {
        return Err("unrecognized or unsuccessful Codex patch response".into());
    }
    // Codex groups by action in its response. Dispatch order still follows the patch.
    let mut expected = edits
        .iter()
        .map(|edit| match edit {
            Edit::Add(path) => format!("A {path}"),
            Edit::Update(path) => format!("M {path}"),
            Edit::Delete(path) => format!("D {path}"),
        })
        .collect::<Vec<_>>();
    let mut observed = lines.collect::<Vec<_>>();
    expected.sort_unstable();
    observed.sort_unstable();
    if expected != observed {
        return Err("Codex patch response does not match the requested edits".into());
    }
    Ok(())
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
