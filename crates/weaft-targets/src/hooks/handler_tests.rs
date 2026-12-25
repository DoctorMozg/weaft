use crate::hooks::test_support::*;
use crate::hooks::*;

mod codex {
    use super::*;

    #[test]
    fn mz_handoff_translates_to_identical_bytes() {
        let t = ok("codex", Some("mz-handoff"), MZ_HANDOFF);
        assert_eq!(json(&t), MZ_HANDOFF);
        assert!(t.notices.is_empty());
    }

    #[test]
    fn mz_knowledge_is_rejected_on_its_if_controls() {
        let errs = errors("codex", Some("mz-knowledge"), MZ_KNOWLEDGE);
        for handler in [
            "/hooks/PostToolUse/0/hooks/0",
            "/hooks/PostToolUse/1/hooks/0",
        ] {
            let e = error_within(&errs, handler, &unverified_control("if", "codex"));
            assert_eq!(e.host, "codex");
            assert_eq!(e.plugin.as_deref(), Some("mz-knowledge"));
            assert_eq!(e.source_path, PathBuf::from(SRC));
            let shown = e.to_string();
            for part in ["codex", "mz-knowledge", SRC, e.pointer.as_str()] {
                assert!(shown.contains(part), "`{shown}` lacks {part}");
            }
        }
        assert!(
            errs.iter()
                .all(|e| !within(&e.pointer, "/hooks/SessionStart"))
        );
    }

    #[test]
    fn mz_memory_without_routes_is_rejected() {
        let errs = errors("codex", Some("mz-memory"), MZ_MEMORY);
        error_within(
            &errs,
            "/hooks/PostToolUse/0",
            "matcher token `AskUserQuestion` has no verified equivalent",
        );
        error_within(
            &errs,
            "/hooks/SessionEnd/0",
            "`SessionEnd` to `SessionEnd` on codex has a constrained default timeout; set an explicit `timeout`",
        );
        assert!(
            errs.iter()
                .all(|e| !within(&e.pointer, "/hooks/SessionStart")
                    && !within(&e.pointer, "/hooks/UserPromptSubmit"))
        );
    }

    #[test]
    fn mz_memory_with_authored_routes_translates() {
        let t = ok("codex", Some("mz-memory"), MZ_MEMORY_CODEX_ROUTES);
        let expected = pretty(
            r#"{"hooks": {
                    "UserPromptSubmit": [
                        {"hooks": [{"type": "command", "command": "\"${PLUGIN_ROOT}\"/scripts/journal-prompt.sh", "timeout": 30}]},
                        {"hooks": [{"command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/memory-prompt-inject.sh", "type": "command", "timeout": 30}]}
                    ],
                    "SessionStart": [
                        {"hooks": [{"command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/memory-inject.sh", "type": "command"}], "matcher": "startup|clear|compact"}
                    ]
                }}"#,
        );
        assert_eq!(json(&t), expected);
        assert_eq!(t.notices.len(), 2);
        let replaced = &t.notices[0];
        assert_eq!(replaced.pointer, "/hooks/PostToolUse/0/hooks/0");
        assert_eq!(replaced.event, "PostToolUse");
        assert_eq!(replaced.matcher.as_deref(), Some("AskUserQuestion"));
        assert_eq!(replaced.plugin.as_deref(), Some("mz-memory"));
        assert!(matches!(
            &replaced.outcome,
            RouteOutcome::Replaced { event, matcher: None } if event == "UserPromptSubmit"
        ));
        let dropped = &t.notices[1];
        assert_eq!(dropped.pointer, "/hooks/SessionEnd/0/hooks/0");
        assert_eq!(dropped.event, "SessionEnd");
        assert!(matches!(dropped.outcome, RouteOutcome::Dropped));
    }

    #[test]
    fn differing_source_default_timeout_is_made_explicit() {
        let src = one(
            "UserPromptSubmit",
            "",
            r#"{"command": "a.sh", "type": "command"}"#,
        );
        let t = ok("codex", None, &src);
        assert_eq!(
            json(&t),
            "{\n  \"hooks\": {\n    \"UserPromptSubmit\": [\n      {\n        \"hooks\": [\n          {\n            \"command\": \"a.sh\",\n            \"type\": \"command\",\n            \"timeout\": 30\n          }\n        ]\n      }\n    ]\n  }\n}\n"
        );
    }

    #[test]
    fn constrained_timeouts_are_rejected() {
        let handler = r#"{"type": "command", "command": "a.sh"}"#;
        for event in ["SessionEnd", "Interrupt"] {
            let src = one(event, "", handler);
            error_within(
                &errors("codex", None, &src),
                &format!("/hooks/{event}/0"),
                &format!(
                    "`{event}` to `{event}` on codex has a constrained default timeout; set an explicit `timeout`"
                ),
            );
        }
    }

    #[test]
    fn explicit_timeout_admits_constrained_session_end() {
        let src = one(
            "SessionEnd",
            "",
            r#"{"type": "command", "command": "a.sh", "timeout": 5}"#,
        );
        let t = ok("codex", None, &src);
        assert_eq!(json(&t), pretty(&src));
        assert!(t.notices.is_empty());
    }

    #[test]
    fn repeated_groups_and_handlers_stay_as_written() {
        let handler = r#"{"type": "command", "command": "a.sh"}"#;
        let group = format!(r#"{{"matcher": "Bash", "hooks": [{handler}, {handler}]}}"#);
        let src = format!(r#"{{"hooks": {{"PreToolUse": [{group}, {group}]}}}}"#);
        let t = ok("codex", None, &src);
        assert_eq!(json(&t), pretty(&src));
        assert!(t.notices.is_empty());
    }

    #[test]
    fn distinct_groups_made_equal_by_translation_merge() {
        let handler = r#"{"type": "command", "command": "a.sh"}"#;
        let src = format!(
            r#"{{"hooks": {{"PostToolUse": [
                    {{"matcher": "Write", "hooks": [{handler}]}},
                    {{"matcher": "Edit", "hooks": [{handler}]}}
                ]}}}}"#
        );
        let t = ok("codex", None, &src);
        assert_eq!(
            json(&t),
            pretty(&one(
                "PostToolUse",
                r#""matcher": "apply_patch", "#,
                handler
            ))
        );
        assert!(t.notices.is_empty());
    }

    #[test]
    fn routed_group_follows_earlier_destination_contributions() {
        let own = r#"{"type": "command", "command": "u.sh", "timeout": 30}"#;
        let fresh = r#"{"type": "command", "command": "n.sh", "timeout": 30}"#;
        let stop = r#"{"type": "command", "command": "s.sh"}"#;
        let src = format!(
            r#"{{"hooks": {{
                    "UserPromptSubmit": [{{"hooks": [{own}]}}],
                    "PostToolUse": [{{"matcher": "Bash", "hooks": [{{"type": "command", "command": "r.sh", "targets": {{"codex": {{"replace": {{"event": "UserPromptSubmit", "handler": {fresh}}}}}}}}}]}}],
                    "Stop": [{{"hooks": [{stop}]}}]
                }}}}"#
        );
        let t = ok("codex", Some("p"), &src);
        assert_eq!(
            json(&t),
            pretty(&format!(
                r#"{{"hooks": {{
                        "UserPromptSubmit": [{{"hooks": [{own}]}}, {{"hooks": [{fresh}]}}],
                        "Stop": [{{"hooks": [{stop}]}}]
                    }}}}"#
            ))
        );
        let n = assert_single_notice(&t, "codex", "PostToolUse", Some("Bash"));
        assert_eq!(n.pointer, "/hooks/PostToolUse/0/hooks/0");
    }

    #[test]
    fn unverified_execution_controls_are_rejected_by_key() {
        for (key, value) in [
            ("if", r#""Bash(git *)""#),
            ("shell", r#""bash""#),
            ("args", r#"["x"]"#),
            ("asyncRewake", "true"),
            ("onFailure", r#""block""#),
            ("futureKey", "1"),
        ] {
            let src = one(
                "Stop",
                "",
                &format!(r#"{{"type": "command", "command": "a.sh", "{key}": {value}}}"#),
            );
            let errs = errors("codex", None, &src);
            error_within(&errs, H, &unverified_control(key, "codex"));
        }
    }

    #[test]
    fn native_keys_are_kept() {
        let src = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "a.sh", "statusMessage": "Saving", "async": true, "timeout": 7}"#,
        );
        let t = ok("codex", None, &src);
        assert_eq!(
            json(&t),
            pretty(&one(
                "Stop",
                "",
                r#"{"type": "command", "command": "a.sh", "statusMessage": "Saving", "async": true, "timeout": 7}"#
            ))
        );
    }

    #[test]
    fn once_is_an_unverified_execution_control_unless_dropped() {
        let handler = |targets: &str| {
            one(
                "Stop",
                "",
                &format!(r#"{{"type": "command", "command": "./a.sh", "once": true{targets}}}"#),
            )
        };
        for host in ["codex", "antigravity"] {
            let errs = errors(host, Some("p"), &handler(""));
            error_within(&errs, H, &unverified_control("once", host));
            let dropped = ok(
                host,
                Some("p"),
                &handler(&format!(r#", "targets": {{"{host}": {{"drop": true}}}}"#)),
            );
            assert!(!omitted(&dropped, "once"), "{host}");
            assert!(dropped.output.is_none(), "{host}");
        }
    }

    #[test]
    fn event_without_codex_identity_is_rejected() {
        let src = one(
            "Notification",
            "",
            r#"{"type": "command", "command": "a.sh"}"#,
        );
        error_within(
            &errors("codex", None, &src),
            "/hooks/Notification",
            "no verified route for `Notification` on codex: it has no identity event there; add an explicit route or `drop: true`",
        );
    }

    #[test]
    fn document_and_group_extras_are_not_emitted() {
        let src = r#"{"hooks": {"PreToolUse": [{"matcher": "*", "note": "n", "hooks": [{"type": "command", "command": "a.sh"}]}]}, "zeta": 1}"#;
        let t = ok("codex", None, src);
        assert_eq!(
            json(&t),
            "{\n  \"hooks\": {\n    \"PreToolUse\": [\n      {\n        \"matcher\": \"*\",\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"a.sh\"\n          }\n        ]\n      }\n    ]\n  }\n}\n"
        );
        assert!(t.notices.is_empty());
    }

    #[test]
    fn http_handler_is_rejected_unless_dropped() {
        let http = r#"{"type": "http", "url": "https://h"}"#;
        error_within(
            &errors("codex", None, &one("Stop", "", http)),
            H,
            "handler type `http` is not supported on codex",
        );

        let src = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "a.sh"}, {"type": "http", "url": "https://h", "targets": {"codex": {"drop": true}}}"#,
        );
        let t = ok("codex", None, &src);
        assert_eq!(
            json(&t),
            pretty(&one(
                "Stop",
                "",
                r#"{"type": "command", "command": "a.sh"}"#
            ))
        );
        assert_single_notice(&t, "codex", "Stop", None);
    }
}

mod routes {
    use super::*;

    /// A `PostToolUse` command handler replaced on `host` by `handler` at `event`.
    fn replace(host: &str, event: &str, matcher: &str, handler: &str) -> String {
        one(
            "PostToolUse",
            "",
            &format!(
                r#"{{"type": "command", "command": "a.sh", "targets": {{"{host}": {{"replace": {{"event": "{event}"{matcher}, "handler": {handler}}}}}}}}}"#
            ),
        )
    }

    fn assert_replacements_rejected(cases: &[(&str, &str, String, &str)]) {
        for (label, host, src, reason) in cases {
            let errs = errors(host, Some("p"), src);
            let e = error_within(&errs, "/hooks/PostToolUse/0/hooks/0", reason);
            assert_eq!(e.host, *host, "{label}");
        }
    }

    #[test]
    fn non_native_replacement_handlers_are_rejected() {
        let to_prompt = |handler: &str| replace("codex", "UserPromptSubmit", "", handler);
        assert_replacements_rejected(&[
            (
                "non-native key",
                "codex",
                to_prompt(r#"{"type": "command", "command": "n.sh", "if": "Bash"}"#),
                "replacement key `if` is not a codex handler key",
            ),
            (
                "unsupported type",
                "codex",
                to_prompt(r#"{"type": "http", "url": "https://h"}"#),
                "the replacement handler needs a `type` supported on codex",
            ),
            (
                "missing command",
                "codex",
                to_prompt(r#"{"type": "command"}"#),
                "a replacement `command` handler needs a nonblank `command`",
            ),
            (
                "blank command",
                "codex",
                to_prompt(r#"{"type": "command", "command": " "}"#),
                "a replacement `command` handler needs a nonblank `command`",
            ),
            (
                "missing type without a default",
                "codex",
                to_prompt(r#"{"command": "n.sh"}"#),
                "the replacement handler needs a `type` supported on codex",
            ),
        ]);
    }

    #[test]
    fn non_native_replacement_matchers_and_roots_are_rejected() {
        assert_replacements_rejected(&[
            (
                "scoped matcher on an unscoped event",
                "codex",
                replace(
                    "codex",
                    "UserPromptSubmit",
                    r#", "matcher": "Bash""#,
                    r#"{"type": "command", "command": "n.sh"}"#,
                ),
                "replacement matcher `Bash` is not a verified codex matcher for `UserPromptSubmit`",
            ),
            (
                "unverified native tool token",
                "codex",
                replace(
                    "codex",
                    "PostToolUse",
                    r#", "matcher": "Write""#,
                    r#"{"type": "command", "command": "n.sh"}"#,
                ),
                "replacement matcher `Write` is not a verified codex matcher for `PostToolUse`",
            ),
            (
                "plugin root left in an antigravity command",
                "antigravity",
                replace(
                    "antigravity",
                    "PreInvocation",
                    "",
                    r#"{"command": "bash \"${CLAUDE_PLUGIN_ROOT}\"/n.sh"}"#,
                ),
                "a native antigravity command cannot use ${CLAUDE_PLUGIN_ROOT}",
            ),
        ]);
    }
}
