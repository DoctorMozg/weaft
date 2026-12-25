//! Replaying a recorded Codex patch event through the rendered wrapper.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::patch::{Edit, markdown_destinations, patch_edits, verify_response};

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

impl ReplayAdapter {
    pub(super) fn new(wrapper: Value, timeout: Duration) -> Self {
        let rendered = wrapper.to_string();
        Self {
            wrapper,
            rendered,
            timeout,
        }
    }

    /// The wrapper's matcher, as it appears in diagnostics.
    pub(super) fn matcher(&self) -> &Value {
        &self.wrapper["matcher"]
    }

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
