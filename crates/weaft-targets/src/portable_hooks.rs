//! Portable command hooks and packaged Claude compatibility adapter (ADRs 0038 and 0042).

mod patch;
mod replay;

use std::collections::{HashMap, hash_map::Entry};
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

pub use replay::{HookFailure, PatchOutcome, PathFailure, ReplayAdapter, ReplayResult};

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
                    adapter.matcher(),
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
    Ok(ReplayAdapter::new(wrapper, timeout))
}
