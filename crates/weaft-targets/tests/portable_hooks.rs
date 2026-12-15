use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use weaft_targets::portable_hooks::{
    AdapterRequest, EventPolicy, EventSelection, HookEvent, HookFailure, PatchOutcome, RouteMode,
    render_after_file_change, select_event,
};

fn request() -> AdapterRequest<'static> {
    AdapterRequest {
        mode: RouteMode::Replay,
        host: "codex",
        matchers: &["Edit", "Write", "apply_patch"],
        handler: "knowledge",
        timeout: Duration::from_secs(1),
    }
}

fn workspace() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/portable_hook/workspace"
    ))
}

fn event() -> Value {
    let mut event: Value =
        serde_json::from_str(include_str!("fixtures/portable_hook/codex-post-tool.json")).unwrap();
    event["cwd"] = json!(workspace());
    event
}

#[test]
fn replays_one_handler_per_destination_and_combines_context_in_order() {
    let adapter = render_after_file_change(&request()).unwrap();
    let equivalent = render_after_file_change(&AdapterRequest {
        matchers: &["apply_patch"],
        ..request()
    })
    .unwrap();
    assert_eq!(adapter.wrapper_json(), equivalent.wrapper_json());
    let rendered: Value = serde_json::from_str(adapter.wrapper_json()).unwrap();
    assert_eq!(rendered["matcher"], "apply_patch");
    let mut invoked = Vec::new();
    let response = adapter
        .replay(
            workspace(),
            &event(),
            PatchOutcome::Succeeded,
            |input, _| {
                assert_eq!(input["version"], 1);
                assert_eq!(input["event"], "after_file_change");
                assert_eq!(input["tool_use_id"], "fixture-tool");
                let path = input["path"].as_str().unwrap();
                invoked.push(path.to_owned());
                let contents = std::fs::read_to_string(workspace().join(path)).unwrap();
                Ok(json!({"version": 1, "context": contents.trim()}))
            },
        )
        .unwrap();
    assert_eq!(invoked, ["a.md", "b.MD", "c.md"]);
    assert_eq!(response.failures, []);
    assert_eq!(
        response.native_response,
        json!({"hookSpecificOutput": {
            "hookEventName": "PostToolUse",
            "additionalContext": "# Updated\n\nNew\n\n# Last",
        }})
    );
}

#[test]
fn skips_failed_patches_and_rejects_ambiguous_evidence() {
    let adapter = render_after_file_change(&request()).unwrap();
    let invoke = |_: &Value, _: Duration| panic!("unexpected handler call");
    let failed = adapter
        .replay(workspace(), &event(), PatchOutcome::Failed, invoke)
        .unwrap();
    assert_eq!(failed.native_response, json!({}));
    assert!(
        adapter
            .replay(workspace(), &event(), PatchOutcome::Unknown, invoke)
            .is_err()
    );
}

#[test]
fn rejects_stop_events_and_reports_handler_failures() {
    let adapter = render_after_file_change(&request()).unwrap();
    let mut payload = event();
    payload["hook_event_name"] = json!("Stop");
    payload["stop_hook_active"] = json!(true);
    assert!(
        adapter
            .replay(workspace(), &payload, PatchOutcome::Succeeded, |_, _| {
                panic!("stop event reached the edit handler")
            })
            .is_err()
    );
    let response = adapter
        .replay(workspace(), &event(), PatchOutcome::Succeeded, |_, _| {
            Err(HookFailure::HandlerFailed(
                "fixture handler failed".to_owned(),
            ))
        })
        .unwrap();
    assert_eq!(response.native_response, json!({}));
    assert_eq!(response.failures.len(), 3);
    assert_eq!(
        response.failures[0].kind,
        HookFailure::HandlerFailed("fixture handler failed".to_owned())
    );
}

#[test]
fn preserves_successful_context_while_reporting_failure_and_timeout() {
    let adapter = render_after_file_change(&request()).unwrap();
    let response = adapter
        .replay(
            workspace(),
            &event(),
            PatchOutcome::Succeeded,
            |input, timeout| {
                assert!(timeout > Duration::ZERO && timeout <= request().timeout);
                match input["path"].as_str().unwrap() {
                    "a.md" => Err(HookFailure::TimedOut),
                    "b.MD" => Ok(json!({"version": 2, "context": "invalid response"})),
                    _ => Ok(json!({"version": 1, "context": "Last result"})),
                }
            },
        )
        .unwrap();
    assert_eq!(response.failures.len(), 2);
    assert_eq!(response.failures[0].path, "a.md");
    assert_eq!(response.failures[0].kind, HookFailure::TimedOut);
    assert_eq!(response.failures[1].kind, HookFailure::InvalidResponse);
    assert_eq!(
        response.native_response["hookSpecificOutput"]["additionalContext"],
        "Last result"
    );
}

#[test]
fn excludes_paths_outside_workspace_and_checks_full_event_before_invoking() {
    let adapter = render_after_file_change(&request()).unwrap();
    let invoke = |_: &Value, _: Duration| panic!("unexpected handler call");
    let mut payload = event();
    payload["tool_input"]["command"] =
        json!("*** Begin Patch\n*** Add File: ../outside.md\n+x\n*** End Patch");
    let response = adapter
        .replay(workspace(), &payload, PatchOutcome::Succeeded, invoke)
        .unwrap();
    assert_eq!(response.native_response, json!({}));
    payload["tool_input"]["command"] =
        json!("*** Begin Patch\n*** Add File: a.md\n+x\n*** Unknown: b.MD\n*** End Patch");
    assert!(
        adapter
            .replay(workspace(), &payload, PatchOutcome::Succeeded, invoke)
            .is_err()
    );
}

#[test]
fn resolves_relative_patch_paths_from_the_native_working_directory() {
    let adapter = render_after_file_change(&request()).unwrap();
    let mut payload = event();
    payload["cwd"] = json!(workspace().join("subdir"));
    payload["tool_input"]["command"] =
        json!("*** Begin Patch\n*** Add File: a.md\n+x\n*** End Patch");
    let response = adapter
        .replay(
            workspace(),
            &payload,
            PatchOutcome::Succeeded,
            |input, _| {
                assert_eq!(input["path"], "subdir/a.md");
                Ok(json!({"version": 1, "context": "Visited subdir"}))
            },
        )
        .unwrap();
    assert_eq!(
        response.native_response["hookSpecificOutput"]["additionalContext"],
        "Visited subdir"
    );
}

#[test]
fn keeps_unverified_routes_out_of_packages() {
    for invalid in [
        AdapterRequest {
            mode: RouteMode::Package,
            ..request()
        },
        AdapterRequest {
            host: "claude-code",
            ..request()
        },
        AdapterRequest {
            matchers: &["Edit", ".*"],
            ..request()
        },
        AdapterRequest {
            timeout: Duration::ZERO,
            ..request()
        },
        AdapterRequest {
            timeout: Duration::from_secs(600),
            ..request()
        },
    ] {
        assert!(render_after_file_change(&invalid).is_err());
    }
}

#[test]
fn handles_unverified_events_only_as_explicitly_selected() {
    for (event, name) in [
        (HookEvent::SessionStart, "session_start"),
        (HookEvent::SessionEnd, "session_end"),
        (HookEvent::BeforePrompt, "before_prompt"),
        (HookEvent::BeforeTool, "before_tool"),
        (HookEvent::AfterTool, "after_tool"),
        (HookEvent::AfterQuestion, "after_question"),
        (HookEvent::BeforeCompact, "before_compact"),
        (HookEvent::AfterCompact, "after_compact"),
        (HookEvent::AgentStart, "agent_start"),
        (HookEvent::AgentStop, "agent_stop"),
        (HookEvent::TurnEnd, "turn_end"),
    ] {
        let diagnostic = format!("codex {name} has no replay adapter");
        assert_eq!(
            select_event(&request(), event, EventPolicy::Error).err(),
            Some(diagnostic.clone())
        );
        assert!(matches!(
            select_event(&request(), event, EventPolicy::Warn).unwrap(),
            EventSelection::Warning(message) if message == diagnostic
        ));
        assert!(matches!(
            select_event(&request(), event, EventPolicy::Drop).unwrap(),
            EventSelection::Dropped
        ));
    }
}

#[test]
fn replacement_reports_the_change_and_preserves_the_replayed_event_identity() {
    let EventSelection::Replaced {
        adapter,
        diagnostic,
    } = select_event(
        &request(),
        HookEvent::AfterTool,
        EventPolicy::Replace(HookEvent::AfterFileChange),
    )
    .unwrap()
    else {
        panic!("expected an explicit replacement");
    };
    assert!(diagnostic.contains("after_tool"));
    assert!(diagnostic.contains("after_file_change"));
    assert!(diagnostic.contains("codex"));
    let wrapper: Value = serde_json::from_str(adapter.wrapper_json()).unwrap();
    assert_eq!(wrapper["event"], "after_file_change");
    assert_eq!(wrapper["native_event"], "PostToolUse");
    assert!(matches!(
        select_event(&request(), HookEvent::AfterFileChange, EventPolicy::Drop).unwrap(),
        EventSelection::Selected(_)
    ));
}

#[test]
fn rejects_replacements_without_eligible_evidence_and_invalid_adapter_settings() {
    for (requested, replacement) in [
        (HookEvent::AfterQuestion, HookEvent::BeforePrompt),
        (HookEvent::SessionEnd, HookEvent::TurnEnd),
        (HookEvent::SessionEnd, HookEvent::AgentStop),
    ] {
        assert!(select_event(&request(), requested, EventPolicy::Replace(replacement)).is_err());
    }

    for unavailable in [
        AdapterRequest {
            host: "claude-code",
            ..request()
        },
        AdapterRequest {
            mode: RouteMode::Package,
            ..request()
        },
        AdapterRequest {
            timeout: Duration::ZERO,
            ..request()
        },
    ] {
        assert!(
            select_event(
                &unavailable,
                HookEvent::AfterTool,
                EventPolicy::Replace(HookEvent::AfterFileChange),
            )
            .is_err()
        );
    }
}
