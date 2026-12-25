use crate::hooks::test_support::*;
use crate::hooks::*;

mod routes {
    use super::*;

    #[test]
    fn eligible_move_reaches_destination_with_one_notice() {
        let src = one(
            "UserPromptSubmit",
            "",
            r#"{"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/p.sh", "targets": {"antigravity": {"event": "PreInvocation"}}}"#,
        );
        let t = ok("antigravity", Some("p"), &src);
        assert_eq!(
            json(&t),
            pretty(
                r#"{"p": {"PreInvocation": [{"type": "command", "command": "./scripts/p.sh"}]}}"#
            )
        );
        let n = assert_single_notice(&t, "antigravity", "UserPromptSubmit", None);
        assert_eq!(n.pointer, "/hooks/UserPromptSubmit/0/hooks/0");
        assert_eq!(n.plugin.as_deref(), Some("p"));
        assert!(matches!(
            &n.outcome, RouteOutcome::Moved { event } if event == "PreInvocation"
        ));
    }

    #[test]
    fn same_event_replacement_is_qualified_and_noticed() {
        let src = one(
            "PostToolUse",
            r#""matcher": "Write", "#,
            r#"{"type": "command", "command": "f.sh", "if": "Write(//**/*.md)", "targets": {"codex": {"replace": {"event": "PostToolUse", "matcher": "apply_patch", "handler": {"type": "command", "command": "g.sh", "timeout": 20}}}}}"#,
        );
        let t = ok("codex", Some("p"), &src);
        assert_eq!(
            json(&t),
            pretty(
                r#"{"hooks": {"PostToolUse": [{"matcher": "apply_patch", "hooks": [{"type": "command", "command": "g.sh", "timeout": 20}]}]}}"#
            )
        );
        let n = assert_single_notice(&t, "codex", "PostToolUse", Some("Write"));
        assert_eq!(n.pointer, "/hooks/PostToolUse/0/hooks/0");
        assert!(matches!(
            &n.outcome,
            RouteOutcome::Replaced { event, matcher: Some(m) }
                if event == "PostToolUse" && m == "apply_patch"
        ));
    }

    #[test]
    fn same_event_plain_move_is_identity_without_notice() {
        let plain = r#"{"type": "command", "command": "a.sh", "timeout": 5}"#;
        let routed = r#"{"type": "command", "command": "a.sh", "timeout": 5, "targets": {"codex": {"event": "Stop"}}}"#;
        let t = ok("codex", None, &one("Stop", "", routed));
        assert_eq!(
            json(&t),
            "{\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"a.sh\",\n            \"timeout\": 5\n          }\n        ]\n      }\n    ]\n  }\n}\n"
        );
        assert_eq!(json(&t), json(&ok("codex", None, &one("Stop", "", plain))));
        assert!(t.notices.is_empty());
    }

    #[test]
    fn replacing_one_handler_leaves_its_siblings_in_place() {
        let before =
            r#"{"type": "command", "command": "a.sh", "statusMessage": "Checking", "async": true}"#;
        let after = r#"{"type": "command", "command": "c.sh", "timeout": 5}"#;
        let replaced = r#"{"type": "command", "command": "b.sh", "targets": {"codex": {"replace": {"event": "UserPromptSubmit", "handler": {"type": "command", "command": "n.sh", "timeout": 30}}}}}"#;
        let src = one(
            "PostToolUse",
            r#""matcher": "Bash", "#,
            &format!("{before}, {replaced}, {after}"),
        );
        let t = ok("codex", None, &src);
        assert_eq!(
            json(&t),
            pretty(&format!(
                r#"{{"hooks": {{
                        "PostToolUse": [{{"matcher": "Bash", "hooks": [{before}, {after}]}}],
                        "UserPromptSubmit": [{{"hooks": [{{"type": "command", "command": "n.sh", "timeout": 30}}]}}]
                    }}}}"#
            ))
        );
        let n = assert_single_notice(&t, "codex", "PostToolUse", Some("Bash"));
        assert_eq!(n.pointer, "/hooks/PostToolUse/0/hooks/1");
    }

    #[test]
    fn antigravity_prompt_replacement_reaches_pre_invocation() {
        let src = one(
            "UserPromptSubmit",
            "",
            r#"{"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/p.sh", "statusMessage": "s", "targets": {"antigravity": {"replace": {"event": "PreInvocation", "handler": {"type": "command", "command": "./scripts/q.sh", "timeout": 10}}}}}"#,
        );
        let t = ok("antigravity", Some("p"), &src);
        assert_eq!(
            json(&t),
            "{\n  \"p\": {\n    \"PreInvocation\": [\n      {\n        \"type\": \"command\",\n        \"command\": \"./scripts/q.sh\",\n        \"timeout\": 10\n      }\n    ]\n  }\n}\n"
        );
        let n = assert_single_notice(&t, "antigravity", "UserPromptSubmit", None);
        assert_eq!(n.pointer, "/hooks/UserPromptSubmit/0/hooks/0");
        assert_eq!(n.plugin.as_deref(), Some("p"));
        assert!(matches!(
            &n.outcome,
            RouteOutcome::Replaced { event, matcher: None } if event == "PreInvocation"
        ));
    }

    #[test]
    fn antigravity_replacement_may_omit_the_default_type() {
        let src = one(
            "PostToolUse",
            r#""matcher": "Write", "#,
            r#"{"type": "command", "command": "a.sh", "targets": {"antigravity": {"replace": {"event": "PreInvocation", "handler": {"command": "./scripts/x.sh"}}}}}"#,
        );
        let t = ok("antigravity", Some("p"), &src);
        // The native replacement is emitted verbatim: an omitted `type` stays omitted.
        assert_eq!(
            json(&t),
            pretty(r#"{"p": {"PreInvocation": [{"command": "./scripts/x.sh"}]}}"#)
        );
        assert!(!json(&t).contains("a.sh"));
        let n = assert_single_notice(&t, "antigravity", "PostToolUse", Some("Write"));
        assert!(matches!(
            &n.outcome,
            RouteOutcome::Replaced { event, matcher: None } if event == "PreInvocation"
        ));
    }

    #[test]
    fn ineligible_actions_are_rejected_without_remap() {
        let handler_with = |targets: &str| {
            format!(r#"{{"type": "command", "command": "./a.sh", "targets": {targets}}}"#)
        };
        let cases = [
            (
                "codex move on a replacement-only pair",
                "codex",
                "PostToolUse",
                r#"{"codex": {"event": "UserPromptSubmit"}}"#,
                "no eligible move from `PostToolUse` to `UserPromptSubmit` on codex (routes are never remapped)",
            ),
            (
                "codex replace to an unknown event",
                "codex",
                "PostToolUse",
                r#"{"codex": {"replace": {"event": "Bogus", "handler": {"type": "command", "command": "n.sh"}}}}"#,
                "no eligible replacement from `PostToolUse` to `Bogus` on codex (routes are never remapped)",
            ),
            (
                "antigravity replace without a pair",
                "antigravity",
                "SessionStart",
                r#"{"antigravity": {"replace": {"event": "Stop", "handler": {"command": "./n.sh"}}}}"#,
                "no eligible replacement from `SessionStart` to `Stop` on antigravity (routes are never remapped)",
            ),
            (
                "antigravity move on a replacement-only pair",
                "antigravity",
                "PostToolUse",
                r#"{"antigravity": {"event": "PreInvocation"}}"#,
                "no eligible move from `PostToolUse` to `PreInvocation` on antigravity (routes are never remapped)",
            ),
        ];
        for (label, host, event, targets, reason) in cases {
            let src = one(event, "", &handler_with(targets));
            let errs = errors(host, Some("p"), &src);
            let pointer = format!("/hooks/{event}/0/hooks/0");
            assert_eq!(errs.len(), 1, "{label}");
            error_within(&errs, &pointer, reason);
        }
    }

    /// A one-handler `event` group whose handler (plus `extra` members) moves to `to` on Antigravity.
    fn moved(event: &str, group: &str, to: &str, extra: &str) -> String {
        one(
            event,
            group,
            &format!(
                r#"{{"type": "command", "command": "./a.sh"{extra}, "targets": {{"antigravity": {{"event": "{to}"}}}}}}"#
            ),
        )
    }

    #[test]
    fn move_with_explicit_timeout_keeps_it() {
        let t = ok(
            "antigravity",
            Some("p"),
            &moved("UserPromptSubmit", "", "PreInvocation", r#", "timeout": 5"#),
        );
        assert_eq!(
            json(&t),
            pretty(
                r#"{"p": {"PreInvocation": [{"type": "command", "command": "./a.sh", "timeout": 5}]}}"#
            )
        );
        let n = assert_single_notice(&t, "antigravity", "UserPromptSubmit", None);
        assert!(matches!(
            &n.outcome, RouteOutcome::Moved { event } if event == "PreInvocation"
        ));
    }

    #[test]
    fn constrained_source_default_needs_an_explicit_timeout_to_move() {
        let bare = moved("SessionEnd", "", "Stop", "");
        error_within(
            &errors("antigravity", Some("p"), &bare),
            "/hooks/SessionEnd/0/hooks/0",
            "`SessionEnd` to `Stop` on antigravity has a constrained default timeout; set an explicit `timeout`",
        );

        let timed = moved("SessionEnd", "", "Stop", r#", "timeout": 5"#);
        let t = ok("antigravity", Some("p"), &timed);
        assert_eq!(
            json(&t),
            pretty(r#"{"p": {"Stop": [{"type": "command", "command": "./a.sh", "timeout": 5}]}}"#)
        );
        let n = assert_single_notice(&t, "antigravity", "SessionEnd", None);
        assert!(matches!(
            &n.outcome, RouteOutcome::Moved { event } if event == "Stop"
        ));
    }

    #[test]
    fn scoped_matcher_cannot_move_to_a_flat_event() {
        let scoped = moved(
            "UserPromptSubmit",
            r#""matcher": "x", "#,
            "PreInvocation",
            "",
        );
        error_within(
            &errors("antigravity", Some("p"), &scoped),
            "/hooks/UserPromptSubmit/0",
            "scoped matcher `x` cannot reach `PreInvocation` on antigravity, which ignores matchers",
        );

        let match_all = moved(
            "UserPromptSubmit",
            r#""matcher": "*", "#,
            "PreInvocation",
            "",
        );
        assert_eq!(
            json(&ok("antigravity", Some("p"), &match_all)),
            pretty(r#"{"p": {"PreInvocation": [{"type": "command", "command": "./a.sh"}]}}"#)
        );
    }

    #[test]
    fn move_carrying_unverified_controls_is_rejected_by_key() {
        for (key, value) in [
            ("if", r#""Bash(git *)""#),
            ("args", r#"["x"]"#),
            ("shell", r#""bash""#),
        ] {
            let src = moved(
                "UserPromptSubmit",
                "",
                "PreInvocation",
                &format!(r#", "{key}": {value}"#),
            );
            let errs = errors("antigravity", Some("p"), &src);
            error_within(
                &errs,
                "/hooks/UserPromptSubmit/0/hooks/0",
                &unverified_control(key, "antigravity"),
            );
        }
    }

    #[test]
    fn move_omits_cosmetic_status_message_with_advisory() {
        let src = moved(
            "UserPromptSubmit",
            "",
            "PreInvocation",
            r#", "statusMessage": "Saving""#,
        );
        let t = ok("antigravity", Some("p"), &src);
        assert_eq!(
            json(&t),
            pretty(r#"{"p": {"PreInvocation": [{"type": "command", "command": "./a.sh"}]}}"#)
        );
        assert!(omitted(&t, "statusMessage"));
        assert_single_notice(&t, "antigravity", "UserPromptSubmit", None);
    }

    #[test]
    fn dropping_every_handler_discards_the_output() {
        let src = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "a.sh", "targets": {"codex": {"drop": true}}}"#,
        );
        let t = ok("codex", Some("p"), &src);
        assert!(t.output.is_none());
        assert!(has_empty_advisory(&t));
        let n = assert_single_notice(&t, "codex", "Stop", None);
        assert!(matches!(n.outcome, RouteOutcome::Dropped));
    }

    #[test]
    fn routes_for_other_hosts_are_ignored_and_stripped() {
        let src = one(
            "Stop",
            "",
            r#"{"type": "command", "command": "a.sh", "targets": {"antigravity": {"drop": true}, "claude-code": {"event": "SessionStart"}}}"#,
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
        assert!(t.notices.is_empty());
    }
}
