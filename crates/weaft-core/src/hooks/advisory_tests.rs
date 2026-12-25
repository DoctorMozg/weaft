//! Advisories raised for hook documents that still parse.

use super::fixtures::*;
use super::*;
use std::path::Path;

fn advisories(src: &str) -> Vec<HookAdvisory> {
    let (_, advisories) = parse(src);
    assert!(advisories.iter().all(|a| a.path == path()));
    advisories
}

fn within(a: &HookAdvisory, prefix: &str) -> bool {
    a.pointer == prefix || a.pointer.starts_with(&format!("{prefix}/"))
}

#[test]
fn unknown_event_is_advisory_with_pointer() {
    let found = advisories(
        r#"{"hooks": {"FutureEvent": [{"hooks": [{"type": "command", "command": "x.sh"}]}]}}"#,
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(matches!(
        &found[0].kind, HookAdvisoryKind::UnknownEvent { event } if event == "FutureEvent"
    ));
    assert!(
        within(&found[0], "/hooks/FutureEvent"),
        "{}",
        found[0].pointer
    );
}

#[test]
fn unknown_handler_type_is_advisory_not_error() {
    let found = advisories(&with_handler(r#""type": "webhook", "endpoint": "u""#));
    assert!(
        found.iter().any(|a| matches!(
            &a.kind,
            HookAdvisoryKind::UnknownHandlerType { handler_type } if handler_type == "webhook"
        ) && within(a, H)),
        "{found:?}"
    );
}

#[test]
fn handler_key_outside_its_type_is_advisory() {
    let found = advisories(&with_handler(
        r#""type": "command", "command": "x.sh", "url": "https://x", "commandWindows": "x.cmd""#,
    ));
    let keys: Vec<_> = found
        .iter()
        .filter_map(|a| match &a.kind {
            HookAdvisoryKind::UnknownHandlerKey { key, handler_type }
                if handler_type == "command" && within(a, H) =>
            {
                Some(key.as_str())
            },
            _ => None,
        })
        .collect();
    assert_eq!(keys, ["url", "commandWindows"]);
}

#[test]
fn unknown_group_member_is_advisory() {
    let found = advisories(
        r#"{"hooks": {"Stop": [{"note": "n", "hooks": [{"type": "command", "command": "x.sh"}]}]}}"#,
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(matches!(
        &found[0].kind, HookAdvisoryKind::UnknownMember { key } if key == "note"
    ));
    assert!(within(&found[0], "/hooks/Stop/0"));
}

#[test]
fn documented_shapes_produce_no_advisories() {
    let src = r#"{"description": "d", "hooks": {
            "PreToolUse": [{"matcher": "Bash", "hooks": [
                {"type": "command", "command": "a.sh", "if": "Bash(git *)", "timeout": 5, "statusMessage": "s", "async": true, "shell": "bash", "onFailure": "block"},
                {"type": "http", "url": "https://x", "headers": {"a": "b"}, "allowedEnvVars": ["A"]},
                {"type": "mcp_tool", "server": "s", "tool": "t", "input": {"q": 1}},
                {"type": "prompt", "prompt": "p", "model": "m"},
                {"type": "agent", "prompt": "p"}
            ]}]}}"#;
    assert!(advisories(src).is_empty());
}

#[test]
fn advisories_map_to_their_rules() {
    let p = path();
    let field_kinds = [
        HookAdvisoryKind::UnknownEvent { event: "E".into() },
        HookAdvisoryKind::UnknownHandlerType {
            handler_type: "t".into(),
        },
        HookAdvisoryKind::UnknownHandlerKey {
            key: "k".into(),
            handler_type: "command".into(),
        },
        HookAdvisoryKind::UnknownMember { key: "m".into() },
    ];
    for kind in field_kinds {
        let advisory = HookAdvisory {
            path: p.clone(),
            pointer: "/hooks/E".into(),
            kind,
        };
        let diag = advisory.to_diagnostic();
        assert_eq!(diag.rule().code(), "WLC005");
        assert!(!diag.is_error());
        assert_eq!(diag.location.as_deref(), Some(SRC_PATH));
    }

    let stray = Path::new("plugins/p/hooks/notes.txt");
    let diag = HookAdvisory {
        path: stray.to_path_buf(),
        pointer: String::new(),
        kind: HookAdvisoryKind::UnrelatedFile,
    }
    .to_diagnostic();
    assert_eq!(diag.rule().code(), "WLP022");
    assert!(!diag.is_error());
    assert!(diag.message.contains("notes.txt"), "{}", diag.message);
    assert!(
        diag.message.contains("hooks/hooks.json"),
        "{}",
        diag.message
    );
}
