use super::*;
use std::path::{Path, PathBuf};
use weaft_core::hooks::HookDocument;
use weaft_hosts::capability;
use weaft_hosts::ordered_json::{decode_json, encode_json};

const SRC: &str = "plugins/p/hooks/hooks.json";
const H: &str = "/hooks/Stop/0/hooks/0";

#[test]
fn antigravity_adapted_patch_is_gated_until_package_evidence() {
    let src = MZ_KNOWLEDGE.replace(
        r#""type": "command""#,
        r#""type": "command", "targets": {"antigravity": {"adapt": true}}"#,
    );
    let errors = errors("antigravity", Some("knowledge"), &src);
    assert_eq!(errors.len(), 3);
    assert!(
        errors
            .iter()
            .all(|error| error.reason.contains("pinned host evidence"))
    );
    let caps = capability::by_id("antigravity").unwrap();
    let ctx = HookContext {
        host: caps.id,
        plugin: Some("knowledge"),
        source_path: Path::new(SRC),
    };
    let output = translate_candidate(&doc(&src), caps.hook_dialect.unwrap(), &ctx)
        .unwrap()
        .output
        .unwrap();
    let native: serde_json::Value = serde_json::from_str(&output.to_json()).unwrap();
    let patch = native["knowledge"]["PostToolUse"].as_array().unwrap();
    assert_eq!(patch.len(), 2);
    assert_eq!(patch[0]["matcher"], "write_file");
    assert_eq!(patch[1]["matcher"], "edit_file");
    assert_eq!(patch[1]["hooks"][0]["timeout"], 601);
}

fn candidate(src: &str) -> Result<HookTranslation, Vec<HookTranslationError>> {
    let caps = capability::by_id("codex").unwrap();
    let ctx = HookContext {
        host: caps.id,
        plugin: Some("knowledge"),
        source_path: Path::new(SRC),
    };
    translate_candidate(&doc(src), caps.hook_dialect.unwrap(), &ctx)
}

#[test]
fn candidate_coalesces_edit_and_write_and_preserves_claude_controls() {
    let src = MZ_KNOWLEDGE.replace(
        r#""type": "command""#,
        r#""type": "command", "timeout": 15, "targets": {"codex": {"adapt": true}}"#,
    );
    let output = candidate(&src).unwrap().output.unwrap();
    assert_eq!(
        ok("codex", Some("knowledge"), &src).output.as_ref(),
        Some(&output)
    );
    assert!(output.needs_adapter());
    assert_eq!(
        output.adapter_scripts(),
        [
            "scripts/frontmatter-normalize.sh",
            "scripts/vault-context.sh",
        ]
    );
    let native: serde_json::Value = serde_json::from_str(&output.to_json()).unwrap();
    let patch = native["hooks"]["PostToolUse"].as_array().unwrap();
    assert_eq!(patch.len(), 1);
    assert_eq!(patch[0]["matcher"], "apply_patch");
    assert_eq!(patch[0]["hooks"][0]["timeout"], 16);
    assert_eq!(
        patch[0]["hooks"][0]["command"],
        r#"python3 "${CLAUDE_PLUGIN_ROOT}/scripts/weaft-adapter.py" codex 'PostToolUse' 'Edit|Write' 'scripts/frontmatter-normalize.sh' 15"#
    );
    let claude = ok("claude-code", Some("knowledge"), &src).output.unwrap();
    assert!(!claude.needs_adapter());
    assert!(claude.to_json().contains("Write(//**/*.md)"));
    assert!(!claude.to_json().contains("adapt"));
}

#[test]
fn candidate_rejects_unsupported_events_and_shell_commands() {
    for (event, matcher, script, message) in [
        (
            "PostToolUse",
            "AskUserQuestion",
            "ok.sh",
            "no candidate adapter",
        ),
        ("Stop", "", "ok.sh", "no candidate adapter"),
        ("SessionEnd", "", "ok.sh", "no candidate adapter"),
        (
            "PostToolUse",
            "Edit",
            "../escape.sh",
            "direct plugin script",
        ),
        (
            "PostToolUse",
            "Edit",
            "ok.sh; other.sh",
            "direct plugin script",
        ),
    ] {
        let doc = serde_json::json!({"hooks": {event: [{
            "matcher": matcher,
            "hooks": [{
                "type": "command",
                "command": format!(r#""${{CLAUDE_PLUGIN_ROOT}}"/scripts/{script}"#),
                "timeout": 10,
                "targets": {"codex": {"adapt": true}},
            }]
        }]}});
        let errors = candidate(&doc.to_string()).unwrap_err();
        assert!(errors[0].reason.contains(message), "{}", errors[0]);
    }
}

#[test]
fn candidate_rejects_conflicting_patch_timeouts() {
    let src = MZ_KNOWLEDGE
        .replacen(
            r#""type": "command""#,
            r#""type": "command", "timeout": 1, "targets": {"codex": {"adapt": true}}"#,
            1,
        )
        .replace(
            r#""type": "command"
"#,
            r#""type": "command", "targets": {"codex": {"adapt": true}}"#,
        );
    let errors = candidate(&src).unwrap_err();
    assert_eq!(
        errors[0].reason,
        "overlapping adapter registrations for PostToolUse and \"scripts/frontmatter-normalize.sh\" differ in matcher or timeout"
    );
}

const MZ_MEMORY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-memory.json"
));
const MZ_KNOWLEDGE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-knowledge.json"
));
const MZ_HANDOFF: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-handoff.json"
));
const MZ_MEMORY_CODEX_ROUTES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-memory-codex-routes.json"
));
const ANTIGRAVITY_QUALIFIED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/antigravity-qualified.json"
));

fn doc(src: &str) -> HookDocument {
    match HookDocument::parse(Path::new(SRC), src) {
        Ok((doc, _)) => doc,
        Err(e) => panic!("fixture must parse: {e}"),
    }
}

fn run(
    host: &str,
    plugin: Option<&str>,
    src: &str,
) -> Result<HookTranslation, Vec<HookTranslationError>> {
    let caps = capability::by_id(host).unwrap();
    let dialect = caps.hook_dialect.expect("host has a hook dialect");
    let ctx = HookContext {
        host: caps.id,
        plugin,
        source_path: Path::new(SRC),
    };
    translate(&doc(src), dialect, &ctx)
}

fn ok(host: &str, plugin: Option<&str>, src: &str) -> HookTranslation {
    match run(host, plugin, src) {
        Ok(t) => t,
        Err(errors) => panic!(
            "{host} translation failed:\n{}",
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        ),
    }
}

fn errors(host: &str, plugin: Option<&str>, src: &str) -> Vec<HookTranslationError> {
    match run(host, plugin, src) {
        Ok(t) => panic!(
            "{host} translation must fail, got {}",
            t.output.map(|o| o.to_json()).unwrap_or_default()
        ),
        Err(errors) => {
            assert!(!errors.is_empty(), "Err must carry at least one error");
            errors
        },
    }
}

fn json(t: &HookTranslation) -> String {
    t.output.as_ref().expect("translation has output").to_json()
}

/// Canonical pretty bytes of a compact JSON literal.
fn pretty(compact: &str) -> String {
    encode_json(&decode_json(compact).expect("expected JSON literal is valid"))
}

/// A document with one `event` group (members `group` then `hooks`) holding `handlers`.
fn one(event: &str, group: &str, handlers: &str) -> String {
    format!(r#"{{"hooks": {{"{event}": [{{{group}"hooks": [{handlers}]}}]}}}}"#)
}

fn within(pointer: &str, prefix: &str) -> bool {
    pointer == prefix || pointer.starts_with(&format!("{prefix}/"))
}

fn error_within<'a>(
    errors: &'a [HookTranslationError],
    prefix: &str,
    reason: &str,
) -> &'a HookTranslationError {
    errors
        .iter()
        .find(|e| within(&e.pointer, prefix) && e.reason == reason)
        .unwrap_or_else(|| {
            panic!(
                "no error `{reason}` within `{prefix}`: {:?}",
                errors
                    .iter()
                    .map(|e| (e.pointer.as_str(), e.reason.as_str()))
                    .collect::<Vec<_>>()
            )
        })
}

fn unverified_control(key: &str, host: &str) -> String {
    format!("`{key}` is an execution control {host} does not verify; drop or route this handler")
}

fn assert_single_notice<'a>(
    t: &'a HookTranslation,
    host: &str,
    event: &str,
    matcher: Option<&str>,
) -> &'a HookRouteNotice {
    assert_eq!(t.notices.len(), 1, "exactly one route notice");
    let n = &t.notices[0];
    assert_eq!(n.host, host);
    assert_eq!(n.source_path, PathBuf::from(SRC));
    assert_eq!(n.event, event);
    assert_eq!(n.matcher.as_deref(), matcher);
    n
}

fn has_empty_advisory(t: &HookTranslation) -> bool {
    t.advisories
        .iter()
        .any(|a| matches!(a, HookTranslationAdvisory::Empty))
}

fn omitted(t: &HookTranslation, key: &str) -> bool {
    t.advisories
        .iter()
        .any(|a| matches!(a, HookTranslationAdvisory::OmittedCosmetic { key: k, .. } if k == key))
}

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
