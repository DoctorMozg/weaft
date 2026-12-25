use crate::hooks::test_support::*;

mod codex {
    use super::*;

    #[test]
    fn edit_and_write_tool_lists_map_to_apply_patch() {
        for (authored, native) in [
            ("Write,Edit", "apply_patch"),
            ("Edit | Write", "apply_patch"),
            ("Write", "apply_patch"),
            ("Bash|Write", "Bash|apply_patch"),
            ("apply_patch", "apply_patch"),
        ] {
            let handler = r#"{"type": "command", "command": "a.sh"}"#;
            let src = one(
                "PostToolUse",
                &format!(r#""matcher": "{authored}", "#),
                handler,
            );
            let expected = one(
                "PostToolUse",
                &format!(r#""matcher": "{native}", "#),
                handler,
            );
            assert_eq!(
                json(&ok("codex", None, &src)),
                pretty(&expected),
                "{authored}"
            );
        }
    }

    #[test]
    fn regex_and_unverified_tool_matchers_are_rejected() {
        for (matcher, reason) in [
            (
                "Edit.*",
                "matcher `Edit.*` is not an exact list; only `|`- or `,`-separated names translate",
            ),
            (
                "^Bash$",
                "matcher `^Bash$` is not an exact list; only `|`- or `,`-separated names translate",
            ),
            ("Read", "matcher token `Read` has no verified equivalent"),
            (
                "AskUserQuestion",
                "matcher token `AskUserQuestion` has no verified equivalent",
            ),
            (
                "mcp__s__t",
                "matcher token `mcp__s__t` has no verified equivalent",
            ),
        ] {
            let src = one(
                "PreToolUse",
                &format!(r#""matcher": "{matcher}", "#),
                r#"{"type": "command", "command": "a.sh"}"#,
            );
            error_within(&errors("codex", None, &src), "/hooks/PreToolUse/0", reason);
        }
    }

    #[test]
    fn value_matchers_normalize_or_reject() {
        let handler = r#"{"type": "command", "command": "a.sh"}"#;
        let src = one("SessionStart", r#""matcher": "startup,resume", "#, handler);
        assert_eq!(
            json(&ok("codex", None, &src)),
            pretty(&one(
                "SessionStart",
                r#""matcher": "startup|resume", "#,
                handler
            ))
        );
        let compact = one("PreCompact", r#""matcher": "auto", "#, handler);
        assert_eq!(json(&ok("codex", None, &compact)), pretty(&compact));
        let bogus = one("SessionStart", r#""matcher": "startup|bogus", "#, handler);
        error_within(
            &errors("codex", None, &bogus),
            "/hooks/SessionStart/0",
            "matcher token `bogus` has no verified equivalent",
        );
    }

    #[test]
    fn unscoped_events_keep_match_all_and_reject_scopes() {
        let handler = r#"{"type": "command", "command": "a.sh"}"#;
        for all in ["*", ""] {
            let src = one("Stop", &format!(r#""matcher": "{all}", "#), handler);
            assert_eq!(json(&ok("codex", None, &src)), pretty(&src), "{all:?}");
        }
        let scoped = one("Stop", r#""matcher": "Bash", "#, handler);
        error_within(
            &errors("codex", None, &scoped),
            "/hooks/Stop/0",
            "scoped matcher `Bash` cannot reach `Stop` on codex, which ignores matchers",
        );
    }
}

mod unscoped_matchers {
    use super::*;

    /// Group prefixes for an absent, empty and match-all matcher.
    const UNSCOPED: [&str; 3] = ["", r#""matcher": "", "#, r#""matcher": "*", "#];

    fn assert_identity(
        host: &str,
        plugin: Option<&str>,
        events: &[&str],
        wrap: fn(&str) -> String,
    ) {
        let handler = r#"{"type": "command", "command": "./a.sh", "timeout": 30}"#;
        for event in events {
            for group in UNSCOPED {
                let src = one(event, group, handler);
                let t = ok(host, plugin, &src);
                let expected = format!(r#""{event}": [{{{group}"hooks": [{handler}]}}]"#);
                assert_eq!(
                    json(&t),
                    pretty(&wrap(&expected)),
                    "{host} {event} {group:?}"
                );
                assert!(t.notices.is_empty(), "{host} {event} {group:?}");
                assert!(t.advisories.is_empty(), "{host} {event} {group:?}");
            }
        }
    }

    #[test]
    fn codex_tool_events_keep_unscoped_matchers_as_authored() {
        let wrap = |events: &str| format!(r#"{{"hooks": {{{events}}}}}"#);
        assert_identity("codex", None, &["PreToolUse", "PostToolUse"], wrap);
    }

    #[test]
    fn codex_value_events_keep_unscoped_matchers_as_authored() {
        let wrap = |events: &str| format!(r#"{{"hooks": {{{events}}}}}"#);
        assert_identity("codex", None, &["SessionStart", "PreCompact"], wrap);
    }

    #[test]
    fn antigravity_tool_events_keep_unscoped_matchers_as_authored() {
        let wrap = |events: &str| format!(r#"{{"p": {{{events}}}}}"#);
        assert_identity(
            "antigravity",
            Some("p"),
            &["PreToolUse", "PostToolUse"],
            wrap,
        );
    }

    #[test]
    fn codex_unscoped_tool_matcher_bytes_are_exact() {
        let src = one(
            "PreToolUse",
            r#""matcher": "*", "#,
            r#"{"type": "command", "command": "a.sh"}"#,
        );
        assert_eq!(
            json(&ok("codex", None, &src)),
            "{\n  \"hooks\": {\n    \"PreToolUse\": [\n      {\n        \"matcher\": \"*\",\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"a.sh\"\n          }\n        ]\n      }\n    ]\n  }\n}\n"
        );
    }
}
