//! Fixtures shared by the hook tests.

use super::*;
use crate::diag::HookSourceError;
use std::path::PathBuf;
use weaft_hosts::ordered_json::encode_json;

pub(crate) const SRC_PATH: &str = "plugins/p/hooks/hooks.json";
pub(crate) const H: &str = "/hooks/Stop/0/hooks/0";

pub(crate) const MZ_MEMORY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-memory.json"
));
pub(crate) const MZ_KNOWLEDGE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-knowledge.json"
));
pub(crate) const MZ_HANDOFF: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-handoff.json"
));

pub(crate) fn path() -> PathBuf {
    PathBuf::from(SRC_PATH)
}

pub(crate) fn parse(src: &str) -> (HookDocument, Vec<HookAdvisory>) {
    HookDocument::parse(&path(), src).unwrap_or_else(|e| panic!("parse failed: {e}"))
}

pub(crate) fn parse_err(src: &str) -> HookSourceError {
    HookDocument::parse(&path(), src).expect_err(src)
}

/// A document with one `Stop` handler (pointer [`H`]) whose members are `handler`.
pub(crate) fn with_handler(handler: &str) -> String {
    format!(r#"{{"hooks": {{"Stop": [{{"hooks": [{{{handler}}}]}}]}}}}"#)
}

/// A command handler carrying `targets` set to `targets`.
pub(crate) fn with_targets(targets: &str) -> String {
    with_handler(&format!(
        r#""type": "command", "command": "x.sh", "targets": {targets}"#
    ))
}

/// The error names the file and points at `within` or one of its members.
pub(crate) fn assert_error_within(label: &str, err: &HookSourceError, within: &str) {
    assert_eq!(err.path, path(), "{label}: path");
    assert!(
        err.pointer == within || err.pointer.starts_with(&format!("{within}/")),
        "{label}: pointer `{}` not within `{within}`",
        err.pointer
    );
    let shown = err.to_string();
    assert!(
        shown.contains(SRC_PATH),
        "{label}: display `{shown}` lacks path"
    );
    if !err.pointer.is_empty() {
        assert!(
            shown.contains(&err.pointer),
            "{label}: display `{shown}` lacks pointer"
        );
    }
}

pub(crate) fn assert_all_within(cases: &[(&str, String, &str, &str)]) {
    for (label, src, within, message) in cases {
        let err = parse_err(src);
        assert_eq!(err.message, *message, "{label}: message");
        assert_error_within(label, &err, within);
    }
}

pub(crate) fn event_names(doc: &HookDocument) -> Vec<&str> {
    doc.events.iter().map(|e| e.name.as_str()).collect()
}

pub(crate) fn field_keys(handler: &HookHandler) -> Vec<&str> {
    handler.fields.iter().map(|(k, _)| k.as_str()).collect()
}

pub(crate) fn string(s: &str) -> JsonValue {
    JsonValue::String(s.to_owned())
}

/// Order-sensitive textual summary of a document, independent of IR trait derives.
pub(crate) fn summary(doc: &HookDocument) -> Vec<String> {
    let object =
        |members: &[(String, JsonValue)]| encode_json(&JsonValue::Object(members.to_vec()));
    let mut out = vec![
        format!("description={:?}", doc.description),
        format!("extra={}", object(&doc.extra)),
    ];
    for event in &doc.events {
        out.push(format!("event {}", event.name));
        for group in &event.groups {
            out.push(format!(
                "  group matcher={:?} extra={}",
                group.matcher,
                object(&group.extra)
            ));
            for handler in &group.handlers {
                out.push(format!("    handler {}", object(&handler.fields)));
                for (host, action) in &handler.routes {
                    let action = match action {
                        RouteAction::Move { event } => format!("move {event}"),
                        RouteAction::Drop => "drop".to_owned(),
                        RouteAction::Adapt => "adapt".to_owned(),
                        RouteAction::Replace {
                            event,
                            matcher,
                            handler,
                        } => format!("replace {event} {matcher:?} {}", object(handler)),
                    };
                    out.push(format!("      route {host}: {action}"));
                }
            }
        }
    }
    out
}
