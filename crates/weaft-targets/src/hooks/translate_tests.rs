use crate::hooks::test_support::*;
use crate::hooks::*;

mod claude {
    use super::*;

    #[test]
    fn port_fixtures_translate_to_identical_bytes() {
        for src in [MZ_MEMORY, MZ_KNOWLEDGE, MZ_HANDOFF] {
            let t = ok("claude-code", Some("p"), src);
            assert_eq!(json(&t), src);
            assert!(t.notices.is_empty());
            assert!(t.advisories.is_empty());
        }
    }

    #[test]
    fn route_keys_are_stripped_keeping_member_order() {
        let t = ok("claude-code", Some("mz-memory"), MZ_MEMORY_CODEX_ROUTES);
        assert_eq!(json(&t), MZ_MEMORY);
        assert!(t.notices.is_empty(), "codex routes give no Claude notice");
    }

    #[test]
    fn extras_repetitions_and_order_are_kept() {
        let handler = r#"{"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}\"/a.sh {{ x }}", "once": true}"#;
        let http = r#"{"url": "https://h", "type": "http", "custom": [1, 2.50]}"#;
        let src_with = |targets: &str| {
            format!(
                r#"{{"description": "d", "hooks": {{
                        "Stop": [{{"hooks": [{handler}, {handler}], "note": "n"}}, {{"hooks": [{handler}, {handler}]}}],
                        "PreToolUse": [{{"hooks": [{{"type": "command", "command": "b.sh"{targets}}}, {http}], "matcher": "Edit.*"}}]
                    }}, "zeta": 1}}"#
            )
        };
        let t = ok(
            "claude-code",
            None,
            &src_with(r#", "targets": {"codex": {"drop": true}}"#),
        );
        assert_eq!(json(&t), pretty(&src_with("")));
        assert!(t.notices.is_empty());
    }

    #[test]
    fn same_event_move_is_identity_without_notice() {
        let routed = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "a.sh", "targets": {"claude-code": {"event": "Stop"}}}"#,
        );
        let t = ok("claude-code", None, &routed);
        assert_eq!(
            json(&t),
            pretty(&one(
                "Stop",
                "",
                r#"{"type": "command", "command": "a.sh"}"#
            ))
        );
        assert!(t.notices.is_empty());
    }

    #[test]
    fn explicit_drop_withdraws_handler_with_notice() {
        let src = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "a.sh"}, {"type": "command", "command": "b.sh", "targets": {"claude-code": {"drop": true}}}"#,
        );
        let t = ok("claude-code", Some("p"), &src);
        assert_eq!(
            json(&t),
            pretty(&one(
                "Stop",
                "",
                r#"{"type": "command", "command": "a.sh"}"#
            ))
        );
        let n = assert_single_notice(&t, "claude-code", "Stop", None);
        assert_eq!(n.pointer, "/hooks/Stop/0/hooks/1");
        assert!(matches!(n.outcome, RouteOutcome::Dropped));
    }

    #[test]
    fn cross_event_move_is_rejected_without_implicit_remap() {
        let src = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "a.sh", "targets": {"claude-code": {"event": "SessionStart"}}}"#,
        );
        let errs = errors("claude-code", Some("p"), &src);
        let e = error_within(
            &errs,
            H,
            "no eligible move from `Stop` to `SessionStart` on claude-code (routes are never remapped)",
        );
        assert_eq!(e.host, "claude-code");
        assert_eq!(e.plugin.as_deref(), Some("p"));
    }

    #[test]
    fn replacement_is_rejected_even_on_the_same_event() {
        let src = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "a.sh", "targets": {"claude-code": {"replace": {"event": "Stop", "handler": {"type": "command", "command": "n.sh"}}}}}"#,
        );
        error_within(
            &errors("claude-code", None, &src),
            H,
            "no eligible replacement from `Stop` to `Stop` on claude-code (routes are never remapped)",
        );
    }

    #[test]
    fn interleaved_members_keep_their_positions() {
        let src = pretty(
            r#"{"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "a.sh"}], "note": "n"}]}, "description": "d"}"#,
        );
        let t = ok("claude-code", Some("p"), &src);
        assert_eq!(json(&t), src);
        assert!(t.notices.is_empty());
    }

    #[test]
    fn http_handler_passes_through() {
        let src = one(
            "Stop",
            "",
            r#"{"type": "http", "url": "https://h", "timeout": 5}"#,
        );
        assert_eq!(json(&ok("claude-code", None, &src)), pretty(&src));
    }

    #[test]
    fn unknown_event_passes_through_as_identity() {
        let src = one(
            "MadeUpEvent",
            r#""matcher": "Anything.*", "#,
            r#"{"type": "command", "command": "a.sh", "accent": "red"}"#,
        );
        let t = ok("claude-code", Some("p"), &src);
        assert_eq!(json(&t), pretty(&src));
        assert!(t.notices.is_empty());
        assert!(t.advisories.is_empty());
    }

    #[test]
    fn document_without_handlers_is_discarded() {
        for src in [r#"{"hooks": {}}"#, r#"{"hooks": {"Stop": []}}"#] {
            let t = ok("claude-code", None, src);
            assert!(t.output.is_none(), "{src}");
            assert!(has_empty_advisory(&t), "{src}");
            assert!(t.notices.is_empty());
        }
    }
}

mod antigravity {
    use super::*;

    #[test]
    fn port_scoped_session_start_is_rejected() {
        let errs = errors("antigravity", Some("mz-handoff"), MZ_HANDOFF);
        let e = error_within(
            &errs,
            "/hooks/SessionStart/0",
            "scoped matcher `startup|clear|compact` cannot reach `SessionStart` on antigravity, which ignores matchers",
        );
        assert_eq!(e.host, "antigravity");
    }

    #[test]
    fn mz_knowledge_is_rejected() {
        let errs = errors("antigravity", Some("mz-knowledge"), MZ_KNOWLEDGE);
        for handler in [
            "/hooks/PostToolUse/0/hooks/0",
            "/hooks/PostToolUse/1/hooks/0",
        ] {
            error_within(&errs, handler, &unverified_control("if", "antigravity"));
        }
        let e = error_within(
            &errs,
            "/hooks/SessionStart/0",
            "scoped matcher `startup|clear|compact` cannot reach `SessionStart` on antigravity, which ignores matchers",
        );
        assert_eq!(e.host, "antigravity");
        assert_eq!(e.plugin.as_deref(), Some("mz-knowledge"));
    }

    #[test]
    fn qualified_fixture_emits_plugin_group_with_explicit_stop_drop() {
        let t = ok("antigravity", Some("mz-handoff"), ANTIGRAVITY_QUALIFIED);
        assert_eq!(
            json(&t),
            "{\n  \"mz-handoff\": {\n    \"SessionStart\": [\n      {\n        \"type\": \"command\",\n        \"command\": \"./scripts/handoff-session.sh\",\n        \"timeout\": 600\n      }\n    ]\n  }\n}\n"
        );
        let n = assert_single_notice(&t, "antigravity", "Stop", None);
        assert_eq!(n.plugin.as_deref(), Some("mz-handoff"));
        assert_eq!(n.pointer, H);
        assert!(matches!(n.outcome, RouteOutcome::Dropped));
        assert!(t.advisories.iter().any(|a| matches!(
            a,
            HookTranslationAdvisory::OmittedCosmetic { pointer, .. } if pointer == "/description"
        )));
    }

    #[test]
    fn tool_matchers_and_unquoted_root_are_rewritten() {
        let src = one(
            "PreToolUse",
            r#""matcher": "Bash|Write", "#,
            r#"{"type": "command", "command": "${CLAUDE_PLUGIN_ROOT}/scripts/guard.sh"}"#,
        );
        assert_eq!(
            json(&ok("antigravity", Some("p"), &src)),
            pretty(
                r#"{"p": {"PreToolUse": [{"matcher": "run_command|write_file", "hooks": [{"type": "command", "command": "./scripts/guard.sh", "timeout": 600}]}]}}"#
            )
        );
    }

    #[test]
    fn flat_event_accepts_match_all_and_rejects_scopes() {
        let handler = r#"{"type": "command", "command": "./s.sh", "timeout": 30}"#;
        let all = one("Stop", r#""matcher": "*", "#, handler);
        assert_eq!(
            json(&ok("antigravity", Some("p"), &all)),
            pretty(&format!(r#"{{"p": {{"Stop": [{handler}]}}}}"#))
        );
        let scoped = one("Stop", r#""matcher": "startup", "#, handler);
        error_within(
            &errors("antigravity", Some("p"), &scoped),
            "/hooks/Stop/0",
            "scoped matcher `startup` cannot reach `Stop` on antigravity, which ignores matchers",
        );
    }

    #[test]
    fn non_leading_plugin_root_is_rejected() {
        let src = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "bash \"${CLAUDE_PLUGIN_ROOT}\"/scripts/x.sh"}"#,
        );
        error_within(
            &errors("antigravity", Some("p"), &src),
            H,
            "only a leading ${CLAUDE_PLUGIN_ROOT} can be rewritten for antigravity",
        );
    }

    #[test]
    fn status_message_is_cosmetic_but_async_is_not() {
        let src = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "./s.sh", "statusMessage": "Saving", "timeout": 30}"#,
        );
        let t = ok("antigravity", Some("p"), &src);
        assert_eq!(
            json(&t),
            pretty(r#"{"p": {"Stop": [{"type": "command", "command": "./s.sh", "timeout": 30}]}}"#)
        );
        assert!(omitted(&t, "statusMessage"));

        let asynchronous = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "./s.sh", "async": true}"#,
        );
        let errs = errors("antigravity", Some("p"), &asynchronous);
        error_within(&errs, H, &unverified_control("async", "antigravity"));
    }

    #[test]
    fn plugin_group_envelope_requires_a_plugin_name() {
        let src = one("Stop", "", r#"{"type": "command", "command": "./s.sh"}"#);
        let errs = run("antigravity", None, &src).unwrap_err();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].pointer, "");
        assert_eq!(
            errs[0].reason,
            "this host groups hooks under a plugin name, but no plugin was given"
        );
    }

    #[test]
    fn http_handler_is_rejected() {
        let src = one("Stop", "", r#"{"type": "http", "url": "https://h"}"#);
        error_within(
            &errors("antigravity", Some("p"), &src),
            H,
            "handler type `http` is not supported on antigravity",
        );
    }

    #[test]
    fn document_and_group_extras_are_not_emitted() {
        let src = r#"{"hooks": {"PreToolUse": [{"matcher": "*", "note": "n", "hooks": [{"type": "command", "command": "./a.sh", "timeout": 30}]}]}, "zeta": 1}"#;
        let t = ok("antigravity", Some("p"), src);
        assert_eq!(
            json(&t),
            "{\n  \"p\": {\n    \"PreToolUse\": [\n      {\n        \"matcher\": \"*\",\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"./a.sh\",\n            \"timeout\": 30\n          }\n        ]\n      }\n    ]\n  }\n}\n"
        );
        assert!(t.notices.is_empty());
    }

    #[test]
    fn non_identity_event_authored_by_name_is_rejected() {
        let src = one(
            "PreInvocation",
            "",
            r#"{"type": "command", "command": "./a.sh", "timeout": 30}"#,
        );
        let errs = errors("antigravity", Some("p"), &src);
        error_within(
            &errs,
            "/hooks/PreInvocation",
            "no verified route for `PreInvocation` on antigravity: it has no identity event there; add an explicit route or `drop: true`",
        );
    }
}

mod serialization {
    use super::*;

    #[test]
    fn to_json_is_two_space_pretty_with_trailing_newline() {
        let src = r#"{"description": "d", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "x"}]}]}}"#;
        assert_eq!(
            json(&ok("codex", None, src)),
            "{\n  \"description\": \"d\",\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"x\"\n          }\n        ]\n      }\n    ]\n  }\n}\n"
        );
    }
}
