use super::*;

/// Claude Code rejects the plain move on `PostToolUse`; Codex has no `Notification` event.
const BOTH_FAIL: &str = r#"{"hooks":{"PostToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh","timeout":30,"targets":{"claude-code":{"event":"Stop"}}}]}],"Notification":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/notify.sh","timeout":10}]}]}}"#;

#[test]
fn rule_config_cannot_suppress_a_hard_route_error() {
    for config in [
        "lint:\n  rules: {WLH006: off}\n  allow: {WLH006: [hook:hooks]}\n",
        "lint:\n  rules: {WLH: off}\n  allow: {WLH: [hook:hooks]}\n",
    ] {
        let project = Collection::new(BOTH, config);
        project.plugin("memo", CLAUDE_FAILS, FAILING_SCRIPTS);
        for args in [&["lint"][..], &["build", "--out", "out"]] {
            let run = project.run(args);
            failed(&run, &format!("{args:?} with {config:?}"));
            assert_claude_failure(&stderr(&run));
        }
        assert_codex_published(&project, "out");
    }
}

#[test]
fn every_failing_host_reports_its_own_route_error_in_one_run() {
    let project = Collection::new(BOTH, "");
    project.plugin(
        "memo",
        BOTH_FAIL,
        &["frontmatter-normalize.sh", "notify.sh"],
    );
    for (args, what) in [
        (&["build", "--out", "out"][..], "build"),
        (&["lint"], "lint"),
    ] {
        let run = project.run(args);
        failed(&run, what);
        let log = stderr(&run);
        // Collecting, not failing fast: the second host is still translated and reported.
        for (host, pointer) in [
            ("claude-code", "/hooks/PostToolUse/0/hooks/0"),
            ("codex", "/hooks/Notification"),
        ] {
            let lines = failure_lines(&log, host);
            assert!(
                !lines.is_empty()
                    && lines
                        .iter()
                        .all(|line| line.contains("[memo]") && line.contains(MEMO_HOOKS)),
                "{what}: WLH006 for {host}\n{log}"
            );
            assert!(
                lines.iter().any(|line| line.contains(pointer)),
                "{what}: {host} names {pointer}\n{log}"
            );
        }
        assert!(notice_lines(&log).is_empty(), "{what}\n{log}");
    }
    for host in HOSTS {
        assert!(
            !project.exists(&format!("out/{host}/{MEMO_HOOKS}")),
            "{host}"
        );
    }
}

#[test]
fn unread_routes_to_drop_hosts_are_known_or_unknown_with_exact_identity() {
    let project = Collection::new("claude-code, codex, cursor, opencode", "");
    let source = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-log.sh","timeout":20,"targets":{"cursor":{"drop":true},"codex":{"drop":true}}}]}],"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":20,"targets":{"cursor":{"event":"SessionEnd"},"opencode":{"drop":true}}},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":20,"targets":{"cursor":{"event":"AfterEverything"}}}]}]}}"#;
    project.plugin("memo", source, &["session-log.sh", "stop-log.sh"]);
    let linted = project.run(&["lint"]);
    succeeded(&linted, "compiler lint");
    let log = stderr(&linted);
    for (rule, host, pointer) in [
        (
            "WLC003",
            "cursor",
            "/hooks/SessionStart/0/hooks/0/targets/cursor",
        ),
        ("WLC003", "cursor", "/hooks/Stop/0/hooks/0/targets/cursor"),
        (
            "WLC003",
            "opencode",
            "/hooks/Stop/0/hooks/0/targets/opencode",
        ),
        ("WLC005", "cursor", "/hooks/Stop/0/hooks/1/targets/cursor"),
    ] {
        let lines = unread_lines(&log, rule, pointer);
        assert_eq!(lines.len(), 1, "{rule} at {pointer}\n{log}");
        // The pointer itself spells `targets/<host>`, so the host must appear elsewhere.
        let rest = lines[0].replace(pointer, "");
        for fact in ["[memo]", host, MEMO_HOOKS] {
            assert!(rest.contains(fact), "{rule} names {fact}\n{log}");
        }
    }
    // Only the Codex drop is an admitted action; unread routes are neither notices nor failures.
    assert_notices(
        &log,
        &[Notice {
            host: "codex",
            event: "SessionStart",
            matcher: None,
            pointer: "/hooks/SessionStart/0/hooks/0",
            outcome: Outcome::Withdrawn,
        }],
        &HOSTS,
        "compiler lint",
    );
    assert!(!log.contains("[WLH006 "), "{log}");
    // Codex reads its route, so that route is neither known-unread nor unknown.
    for rule in ["WLC003", "WLC005"] {
        let pointer = "/hooks/SessionStart/0/hooks/0/targets/codex";
        assert!(
            unread_lines(&log, rule, pointer).is_empty(),
            "{rule} at {pointer}\n{log}"
        );
    }
    for (rule, pointer) in [
        ("WLC005", "/hooks/SessionStart/0/hooks/0/targets/cursor"),
        ("WLC005", "/hooks/Stop/0/hooks/0/targets/cursor"),
        ("WLC005", "/hooks/Stop/0/hooks/0/targets/opencode"),
        ("WLC003", "/hooks/Stop/0/hooks/1/targets/cursor"),
    ] {
        assert!(
            unread_lines(&log, rule, pointer).is_empty(),
            "{rule} at {pointer}\n{log}"
        );
    }
}
