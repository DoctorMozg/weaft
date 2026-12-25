//! Hook documents that parse, and what they parse to.

use super::fixtures::*;
use super::*;

#[test]
fn mz_memory_parses_events_groups_and_handlers_in_source_order() {
    let (doc, advisories) = parse(MZ_MEMORY);
    assert!(advisories.is_empty(), "{advisories:?}");
    assert_eq!(doc.description, None);
    assert!(doc.extra.is_empty());
    assert_eq!(
        event_names(&doc),
        [
            "PostToolUse",
            "SessionEnd",
            "SessionStart",
            "UserPromptSubmit"
        ]
    );
    let post = &doc.events[0].groups[0];
    assert_eq!(post.matcher.as_deref(), Some("AskUserQuestion"));
    assert_eq!(doc.events[1].groups[0].matcher, None);
    let handler = &post.handlers[0];
    assert_eq!(field_keys(handler), ["command", "type"]);
    assert_eq!(handler.handler_type(), "command");
    assert_eq!(
        handler.get("command"),
        Some(&string(
            "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/journal-capture.sh"
        ))
    );
    assert!(handler.routes.is_empty());
}

#[test]
fn mz_knowledge_keeps_both_write_and_edit_groups_with_their_if_controls() {
    let (doc, advisories) = parse(MZ_KNOWLEDGE);
    assert!(
        advisories.is_empty(),
        "`if` is a documented key: {advisories:?}"
    );
    let groups = &doc.events[0].groups;
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].matcher.as_deref(), Some("Write"));
    assert_eq!(groups[1].matcher.as_deref(), Some("Edit"));
    assert_eq!(
        field_keys(&groups[0].handlers[0]),
        ["command", "if", "type"]
    );
    assert_eq!(
        groups[1].handlers[0].get("if"),
        Some(&string("Edit(//**/*.md)"))
    );
}

#[test]
fn mz_handoff_keeps_numeric_timeout_literal() {
    let (doc, _) = parse(MZ_HANDOFF);
    assert_eq!(event_names(&doc), ["SessionStart", "Stop"]);
    let stop = &doc.events[1].groups[0].handlers[0];
    assert_eq!(stop.get("timeout"), Some(&JsonValue::Number("10".into())));
}

#[test]
fn repeated_groups_and_handlers_are_kept() {
    let handler = r#"{"type": "command", "command": "a.sh"}"#;
    let group = format!(r#"{{"hooks": [{handler}, {handler}]}}"#);
    let src = format!(r#"{{"hooks": {{"Stop": [{group}, {group}]}}}}"#);
    let (doc, _) = parse(&src);
    let groups = &doc.events[0].groups;
    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|g| g.handlers.len() == 2));
}

#[test]
fn template_and_variable_syntax_in_commands_is_literal() {
    let cmd = r#"echo {{ x }} {# c #} {% if y %} \"${CLAUDE_PLUGIN_ROOT}\"/s.sh"#;
    let (doc, _) = parse(&with_handler(&format!(
        r#""type": "command", "command": "{cmd}""#
    )));
    assert_eq!(
        doc.events[0].groups[0].handlers[0].get("command"),
        Some(&string(
            r#"echo {{ x }} {# c #} {% if y %} "${CLAUDE_PLUGIN_ROOT}"/s.sh"#
        ))
    );
}

#[test]
fn description_and_document_members_are_kept_in_order() {
    let (doc, advisories) = parse(r#"{"description": "Memory hooks", "hooks": {}, "zeta": [1]}"#);
    assert_eq!(doc.description.as_deref(), Some("Memory hooks"));
    assert!(doc.events.is_empty());
    assert_eq!(
        doc.extra,
        vec![(
            "zeta".to_owned(),
            JsonValue::Array(vec![JsonValue::Number("1".into())])
        )]
    );
    assert!(advisories.iter().any(|a| matches!(
        &a.kind, HookAdvisoryKind::UnknownMember { key } if key == "zeta"
    )));
}

#[test]
fn routes_parse_in_source_order_and_leave_the_fields() {
    let src = with_handler(
        r#""type": "command",
               "targets": {
                 "codex": {"replace": {"event": "UserPromptSubmit", "matcher": "", "handler": {"type": "command", "command": "n.sh", "timeout": 30}}},
                 "antigravity": {"drop": true},
                 "claude-code": {"event": "Stop"}
               },
               "command": "x.sh""#,
    );
    let (doc, advisories) = parse(&src);
    assert!(advisories.is_empty(), "{advisories:?}");
    let handler = &doc.events[0].groups[0].handlers[0];
    assert_eq!(field_keys(handler), ["type", "command"]);
    assert_eq!(handler.get("targets"), None);
    let hosts: Vec<_> = handler.routes.iter().map(|(h, _)| h.as_str()).collect();
    assert_eq!(hosts, ["codex", "antigravity", "claude-code"]);
    match &handler.routes[0].1 {
        RouteAction::Replace {
            event,
            matcher,
            handler,
        } => {
            assert_eq!(event, "UserPromptSubmit");
            assert_eq!(matcher.as_deref(), Some(""));
            let keys: Vec<_> = handler.iter().map(|(k, _)| k.as_str()).collect();
            assert_eq!(keys, ["type", "command", "timeout"]);
        },
        _ => panic!("expected the codex route to be a replacement"),
    }
    assert!(matches!(handler.routes[1].1, RouteAction::Drop));
    assert!(matches!(
        &handler.routes[2].1, RouteAction::Move { event } if event == "Stop"
    ));
}

#[test]
fn adapt_requires_true_and_a_supported_host() {
    let (doc, _) = parse(&with_targets(
        r#"{"codex": {"adapt": true}, "antigravity": {"adapt": true}}"#,
    ));
    let routes = &doc.events[0].groups[0].handlers[0].routes;
    assert!(
        routes
            .iter()
            .all(|(_, action)| *action == RouteAction::Adapt)
    );

    for invalid in [
        r#"{"codex": {"adapt": false}}"#,
        r#"{"codex": {"adapt": true, "drop": true}}"#,
        r#"{"claude-code": {"adapt": true}}"#,
    ] {
        let error = parse_err(&with_targets(invalid));
        assert!(error.message.contains("adapt: true"));
    }
}

#[test]
fn replace_without_matcher_is_unscoped() {
    let (doc, _) = parse(&with_targets(
        r#"{"codex": {"replace": {"event": "Stop", "handler": {"type": "command", "command": "n.sh"}}}}"#,
    ));
    assert!(matches!(
        &doc.events[0].groups[0].handlers[0].routes[0].1,
        RouteAction::Replace { matcher: None, .. }
    ));
}
