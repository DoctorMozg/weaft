use super::*;
use crate::capability;
use std::collections::BTreeSet;

const CLAUDE_EVENTS: [&str; 35] = [
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "PermissionDenied",
    "SessionStart",
    "Setup",
    "SessionEnd",
    "Notification",
    "SubagentStart",
    "SubagentStop",
    "PreCompact",
    "PostCompact",
    "PreModelSwitch",
    "PostModelSwitch",
    "ConfigChange",
    "DirectoryAdded",
    "FileChanged",
    "StopFailure",
    "Interrupt",
    "InstructionsLoaded",
    "UserPromptExpansion",
    "PreSkillShellCommand",
    "Elicitation",
    "ElicitationResult",
    "CwdChanged",
    "UserPromptSubmit",
    "PostToolBatch",
    "Stop",
    "TeammateIdle",
    "TaskCreated",
    "TaskCompleted",
    "WorktreeCreate",
    "WorktreeRemove",
    "MessageDisplay",
];

const CODEX_EVENTS: [&str; 14] = [
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "PreCompact",
    "PostCompact",
    "SessionStart",
    "UserPromptSubmit",
    "Stop",
    "Interrupt",
    "PreModelRequest",
    "PostModelRequest",
    "SessionEnd",
    "SubagentStart",
    "SubagentStop",
];

fn set<'a>(items: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
    items.into_iter().collect()
}

fn rule(dialect: &HookDialect, name: &str) -> &'static HookEventRule {
    dialect
        .event(name)
        .unwrap_or_else(|| panic!("event {name} missing from dialect"))
}

fn event_names(dialect: &HookDialect) -> BTreeSet<&'static str> {
    dialect.events.iter().map(|e| e.name).collect()
}

fn transitions(dialect: &HookDialect) -> BTreeSet<(bool, &'static str, &'static str)> {
    dialect
        .transitions
        .iter()
        .map(|t| (t.action == TransitionAction::Move, t.from, t.to))
        .collect()
}

mod dialects {
    use super::*;

    #[test]
    fn claude_events_are_identity_grouped_with_native_matchers() {
        let d = &CLAUDE_CODE_HOOKS;
        assert!(d.native_source);
        assert_eq!(d.events.len(), CLAUDE_EVENTS.len());
        assert_eq!(event_names(d), set(CLAUDE_EVENTS));
        for name in CLAUDE_EVENTS {
            let r = rule(d, name);
            assert_eq!(r.name, name);
            assert!(r.identity, "{name} identity");
            assert_eq!(r.grouping, HookGrouping::Grouped, "{name} grouping");
            assert_eq!(r.matcher, MatcherDomain::Native, "{name} matcher");
        }
    }

    #[test]
    fn claude_default_timeouts_follow_documented_event_overrides() {
        let d = &CLAUDE_CODE_HOOKS;
        for name in [
            "UserPromptSubmit",
            "Interrupt",
            "PreModelSwitch",
            "PostModelSwitch",
        ] {
            assert_eq!(rule(d, name).timeout, HookTimeout::Seconds(30), "{name}");
        }
        assert_eq!(rule(d, "MessageDisplay").timeout, HookTimeout::Seconds(10));
        assert_eq!(rule(d, "SessionEnd").timeout, HookTimeout::Constrained);
        for name in ["PreToolUse", "PostToolUse", "SessionStart", "Stop", "Setup"] {
            assert_eq!(rule(d, name).timeout, HookTimeout::Seconds(600), "{name}");
        }
    }

    #[test]
    fn codex_events_matchers_and_timeouts() {
        let d = &CODEX_HOOKS;
        assert!(!d.native_source);
        assert_eq!(d.events.len(), 14);
        assert_eq!(event_names(d), set(CODEX_EVENTS));
        for name in CODEX_EVENTS {
            let r = rule(d, name);
            assert!(r.identity, "{name} identity");
            assert_eq!(r.grouping, HookGrouping::Grouped, "{name} grouping");
            let expected_timeout = if matches!(name, "SessionEnd" | "Interrupt") {
                HookTimeout::Constrained
            } else {
                HookTimeout::Seconds(600)
            };
            assert_eq!(r.timeout, expected_timeout, "{name} timeout");
        }
        for name in ["PreToolUse", "PostToolUse", "PermissionRequest"] {
            assert_eq!(
                rule(d, name).matcher,
                MatcherDomain::Tools(&["Bash", "apply_patch"]),
                "{name}"
            );
        }
        for name in ["PreCompact", "PostCompact"] {
            assert_eq!(
                rule(d, name).matcher,
                MatcherDomain::Values(&["manual", "auto"])
            );
        }
        assert_eq!(
            rule(d, "SessionStart").matcher,
            MatcherDomain::Values(&["startup", "resume", "clear", "compact", "fork"])
        );
        for name in [
            "UserPromptSubmit",
            "Stop",
            "Interrupt",
            "PreModelRequest",
            "PostModelRequest",
            "SessionEnd",
            "SubagentStart",
            "SubagentStop",
        ] {
            assert_eq!(rule(d, name).matcher, MatcherDomain::Unscoped, "{name}");
        }
    }

    #[test]
    fn antigravity_events_grouping_and_matchers() {
        let d = &ANTIGRAVITY_HOOKS;
        assert!(!d.native_source);
        assert_eq!(d.events.len(), 6);
        assert_eq!(
            event_names(d),
            set([
                "SessionStart",
                "Stop",
                "PreInvocation",
                "PostInvocation",
                "PreToolUse",
                "PostToolUse",
            ])
        );
        for (name, identity) in [
            ("SessionStart", true),
            ("Stop", true),
            ("PreInvocation", false),
            ("PostInvocation", false),
        ] {
            let r = rule(d, name);
            assert_eq!(r.identity, identity, "{name} identity");
            assert_eq!(r.grouping, HookGrouping::Flat, "{name} grouping");
            assert_eq!(r.matcher, MatcherDomain::Unscoped, "{name} matcher");
        }
        for name in ["PreToolUse", "PostToolUse"] {
            let r = rule(d, name);
            assert!(r.identity, "{name} identity");
            assert_eq!(r.grouping, HookGrouping::Grouped);
            assert_eq!(
                r.matcher,
                MatcherDomain::Tools(&[
                    "run_command",
                    "read_file",
                    "write_file",
                    "edit_file",
                    "ask_question",
                    "search_web",
                ])
            );
        }
        for r in d.events {
            assert_eq!(r.timeout, HookTimeout::Seconds(30), "{} timeout", r.name);
        }
    }

    #[test]
    fn codex_transitions_are_two_replacements_including_same_event() {
        let d = &CODEX_HOOKS;
        assert_eq!(
            transitions(d),
            [
                (false, "PostToolUse", "UserPromptSubmit"),
                (false, "PostToolUse", "PostToolUse"),
            ]
            .into_iter()
            .collect()
        );
        let same = d
            .transition(TransitionAction::Replace, "PostToolUse", "PostToolUse")
            .expect("same-event Codex replacement is eligible");
        assert_eq!(same.action, TransitionAction::Replace);
        assert_eq!((same.from, same.to), ("PostToolUse", "PostToolUse"));
        assert!(
            d.transition(TransitionAction::Move, "PostToolUse", "UserPromptSubmit")
                .is_none(),
            "a replacement pair must not admit a plain move"
        );
        assert!(
            d.transition(TransitionAction::Replace, "UserPromptSubmit", "PostToolUse")
                .is_none(),
            "pairs are directional"
        );
    }

    #[test]
    fn antigravity_transitions_carry_evidence_and_stop_hint() {
        let d = &ANTIGRAVITY_HOOKS;
        assert_eq!(
            transitions(d),
            [
                (false, "PostToolUse", "PreInvocation"),
                (true, "UserPromptSubmit", "PreInvocation"),
                (false, "UserPromptSubmit", "PreInvocation"),
                (true, "SessionEnd", "Stop"),
                (false, "SessionEnd", "Stop"),
            ]
            .into_iter()
            .collect()
        );
        for t in d.transitions {
            assert!(
                !t.evidence.trim().is_empty(),
                "{:?} {}->{} needs evidence",
                t.action,
                t.from,
                t.to
            );
        }
        for action in [TransitionAction::Move, TransitionAction::Replace] {
            let stop = d
                .transition(action, "SessionEnd", "Stop")
                .expect("SessionEnd->Stop eligible");
            let hint = stop.hint.expect("Stop transition carries a hint");
            assert!(hint.contains("unverified"), "hint: {hint}");
        }
        assert!(
            d.transition(TransitionAction::Move, "PostToolUse", "PreInvocation")
                .is_none()
        );
        assert!(
            d.transition(TransitionAction::Replace, "SessionStart", "Stop")
                .is_none()
        );
    }

    #[test]
    fn event_lookup_misses_unknown_and_unregistered_events() {
        assert!(CLAUDE_CODE_HOOKS.event("NotAnEvent").is_none());
        assert!(CODEX_HOOKS.event("Notification").is_none());
        assert!(ANTIGRAVITY_HOOKS.event("UserPromptSubmit").is_none());
        assert!(ANTIGRAVITY_HOOKS.event("SessionEnd").is_none());
        // Lookup is exact: host event names are case-sensitive.
        assert!(CODEX_HOOKS.event("stop").is_none());
    }

    #[test]
    fn claude_handler_keys_follow_documented_type_tables() {
        let common = ["type", "if", "timeout", "statusMessage", "once"];
        let expect =
            |extra: &[&'static str]| common.iter().chain(extra).copied().collect::<BTreeSet<_>>();
        let keys = |t: &str| {
            claude_handler_keys(t)
                .unwrap_or_else(|| panic!("{t} is a Claude handler type"))
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
        };
        assert_eq!(
            keys("command"),
            expect(&[
                "command",
                "args",
                "shell",
                "async",
                "asyncRewake",
                "onFailure"
            ])
        );
        assert_eq!(
            keys("http"),
            expect(&["url", "headers", "allowedEnvVars", "onFailure"])
        );
        assert_eq!(
            keys("mcp_tool"),
            expect(&["server", "tool", "input", "onFailure"])
        );
        assert_eq!(keys("prompt"), expect(&["prompt", "model"]));
        assert_eq!(keys("agent"), expect(&["prompt", "model"]));
        assert_eq!(claude_handler_keys("webhook"), None);
        assert_eq!(claude_handler_keys(""), None);
    }
}

mod capability_wiring {
    use super::*;

    #[test]
    fn hook_dialect_is_attached_only_to_hook_hosts() {
        let attached = |id: &str| {
            capability::by_id(id)
                .unwrap_or_else(|| panic!("missing host {id}"))
                .hook_dialect
        };
        assert_eq!(attached("claude-code"), Some(&CLAUDE_CODE_HOOKS));
        assert_eq!(attached("codex"), Some(&CODEX_HOOKS));
        assert_eq!(attached("antigravity"), Some(&ANTIGRAVITY_HOOKS));
        for id in ["cursor", "agents-md", "opencode", "pi"] {
            assert_eq!(attached(id), None, "{id}");
        }
        assert_eq!(capability::PI_SUBAGENTS.hook_dialect, None);
    }

    #[test]
    fn template_context_does_not_expose_the_hook_dialect() {
        let json = serde_json::to_value(capability::by_id("codex").unwrap()).unwrap();
        assert!(json.get("hook_dialect").is_none());
    }
}

mod json {
    use super::*;

    fn decode(src: &str) -> JsonValue {
        decode_json(src).unwrap_or_else(|e| panic!("decode failed: {e:?}"))
    }

    fn num(text: &str) -> JsonValue {
        JsonValue::Number(text.to_owned())
    }

    #[test]
    fn decode_keeps_member_order_and_value_types() {
        let v = decode(r#"{"z": 1, "a": [true, null, "s"], "m": {"y": false, "b": 2}}"#);
        assert_eq!(
            v,
            JsonValue::Object(vec![
                ("z".into(), num("1")),
                (
                    "a".into(),
                    JsonValue::Array(vec![
                        JsonValue::Bool(true),
                        JsonValue::Null,
                        JsonValue::String("s".into()),
                    ])
                ),
                (
                    "m".into(),
                    JsonValue::Object(vec![
                        ("y".into(), JsonValue::Bool(false)),
                        ("b".into(), num("2")),
                    ])
                ),
            ])
        );
        assert_eq!(
            v.get("a"),
            Some(&JsonValue::Array(vec![
                JsonValue::Bool(true),
                JsonValue::Null,
                JsonValue::String("s".into()),
            ]))
        );
        assert_eq!(v.get("missing"), None);
        assert_eq!(JsonValue::Array(vec![]).get("z"), None);
    }

    #[test]
    fn decode_rejects_duplicate_members_at_every_depth() {
        let cases = [
            (r#"{"hooks": {}, "hooks": {}}"#, "", "hooks"),
            (r#"{"hooks": {"Stop": [], "Stop": []}}"#, "/hooks", "Stop"),
            (
                r#"{"hooks": {"Stop": [{"matcher": "a", "matcher": "b", "hooks": []}]}}"#,
                "/hooks/Stop/0",
                "matcher",
            ),
            (
                r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "type": "http"}]}]}}"#,
                "/hooks/Stop/0/hooks/0",
                "type",
            ),
            (
                r#"{"a": [{"input": {"dupe": 1, "dupe": 2}}]}"#,
                "/a/0/input",
                "dupe",
            ),
        ];
        for (src, pointer, key) in cases {
            let err = decode_json(src).expect_err(src);
            assert_eq!(err.pointer, pointer, "{src}");
            assert!(err.message.contains(key), "{src}: {}", err.message);
        }
    }

    #[test]
    fn pointer_escapes_tilde_and_slash_in_member_names() {
        let err = decode_json(r#"{"a/b": {"c~d": {"x": 1, "x": 2}}}"#).unwrap_err();
        assert_eq!(err.pointer, "/a~1b/c~0d");
    }

    #[test]
    fn decode_rejects_malformed_text() {
        for src in [
            "",
            "{",
            r#"{"a": }"#,
            "{} trailing",
            r#"{"a": 1,}"#,
            "[1 2]",
        ] {
            assert!(decode_json(src).is_err(), "{src:?} must fail");
        }
    }

    #[test]
    fn escape_before_a_multibyte_char_is_an_error_not_a_panic() {
        for src in ["{\"s\": \"\\\u{e9}\"}", "{\"s\": \"a\\\u{1F600}b\"}"] {
            let err = decode_json(src).expect_err(src);
            assert_eq!(err.pointer, "/s", "{src}");
            assert!(
                err.message.contains("invalid string escape"),
                "{src}: {}",
                err.message
            );
        }
    }

    #[test]
    fn numbers_keep_their_literal_text_through_encode() {
        let v = decode(r#"{"a": 10, "b": 1.50, "c": -0, "d": 1e3, "e": 12345678901234567890}"#);
        assert_eq!(v.get("b"), Some(&num("1.50")));
        assert_eq!(v.get("d"), Some(&num("1e3")));
        assert_eq!(
            encode_json(&v),
            "{\n  \"a\": 10,\n  \"b\": 1.50,\n  \"c\": -0,\n  \"d\": 1e3,\n  \"e\": 12345678901234567890\n}\n"
        );
    }

    #[test]
    fn strings_decode_escapes_and_encode_like_serde_json() {
        let v = decode(r#"{"s": "q\"b\\n\n\t\u00e9\/\u0001"}"#);
        assert_eq!(
            v.get("s"),
            Some(&JsonValue::String("q\"b\\n\n\t\u{e9}/\u{1}".into()))
        );
        let expected = serde_json::to_string_pretty(&serde_json::json!({
            "s": "q\"b\\n\n\t\u{e9}/\u{1}"
        }))
        .unwrap()
            + "\n";
        assert_eq!(encode_json(&v), expected);
    }

    #[test]
    fn surrogate_pair_escape_decodes_and_encodes_like_serde_json() {
        let v = decode(r#"{"s": "smile \ud83d\ude00"}"#);
        assert_eq!(
            v.get("s"),
            Some(&JsonValue::String("smile \u{1F600}".into()))
        );
        let expected = serde_json::to_string_pretty(&serde_json::json!({"s": "smile \u{1F600}"}))
            .unwrap()
            + "\n";
        assert_eq!(encode_json(&v), expected);
    }

    #[test]
    fn number_with_leading_zero_is_rejected() {
        for src in [r#"{"a": 01}"#, "[-01]", r#"{"timeout": 007}"#] {
            assert!(serde_json::from_str::<serde_json::Value>(src).is_err());
            assert!(decode_json(src).is_err(), "{src:?} must fail");
        }
        assert_eq!(
            decode("[0, -0.5]"),
            JsonValue::Array(vec![num("0"), num("-0.5")])
        );
    }

    #[test]
    fn encode_is_two_space_pretty_in_stored_order_with_trailing_newline() {
        let v = JsonValue::Object(vec![
            ("z".into(), JsonValue::Bool(true)),
            (
                "a".into(),
                JsonValue::Array(vec![
                    num("1"),
                    JsonValue::Object(vec![("k".into(), JsonValue::Null)]),
                ]),
            ),
            (
                "s".into(),
                JsonValue::String("${CLAUDE_PLUGIN_ROOT} {{ x }}".into()),
            ),
        ]);
        assert_eq!(
            encode_json(&v),
            "{\n  \"z\": true,\n  \"a\": [\n    1,\n    {\n      \"k\": null\n    }\n  ],\n  \"s\": \"${CLAUDE_PLUGIN_ROOT} {{ x }}\"\n}\n"
        );
    }

    #[test]
    fn port_fixtures_round_trip_byte_for_byte() {
        for src in [
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/structured_hooks/mz-memory.json"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/structured_hooks/mz-knowledge.json"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/structured_hooks/mz-handoff.json"
            )),
        ] {
            assert_eq!(encode_json(&decode(src)), src);
        }
    }
}
