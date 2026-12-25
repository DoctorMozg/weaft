use super::*;

fn flat_project(hooks: &str) -> Collection {
    let project = Collection {
        scratch: Scratch::new(),
    };
    project.write(
        "weaft.yaml",
        "name: flat\nversion: 0.1.0\ntargets: {supported: [claude-code, codex, cursor]}\n",
    );
    project.write(
        "skills/review.md",
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    );
    project.write("hooks/hooks.json", hooks);
    project.write("scripts/session-log.sh", SCRIPT);
    project
}

fn assert_one_project_drop_per_host(log: &str) {
    for host in ["claude-code", "codex", "cursor"] {
        let drops = log
            .lines()
            .filter(|line| {
                line.contains("[WLC001 ")
                    && line.contains("`hooks`")
                    && line.contains(&format!("`{host}`"))
            })
            .count();
        assert_eq!(drops, 1, "{host}\n{log}");
    }
}

#[test]
fn unread_route_findings_follow_rule_levels_and_the_hook_selector() {
    let source = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":20,"targets":{"cursor":{"event":"SessionEnd"}}},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":20,"targets":{"cursor":{"event":"AfterEverything"}}}]}]}}"#;
    let known = "/hooks/Stop/0/hooks/0/targets/cursor";
    let unknown = "/hooks/Stop/0/hooks/1/targets/cursor";
    for config in [
        "lint:\n  rules: {WLC003: off}\n",
        "lint:\n  allow: {WLC003: [hook:hooks]}\n",
    ] {
        let project = Collection::new("claude-code, codex, cursor", config);
        project.plugin("memo", source, &["stop-log.sh"]);
        let linted = project.run(&["lint"]);
        succeeded(&linted, config);
        let log = stderr(&linted);
        assert!(
            unread_lines(&log, "WLC003", known).is_empty(),
            "{config}: WLC003 suppressed\n{log}"
        );
        assert_eq!(
            unread_lines(&log, "WLC005", unknown).len(),
            1,
            "{config}: WLC005 stays\n{log}"
        );
        assert!(
            !log.contains("[WLF004 "),
            "{config}: selector resolves\n{log}"
        );
    }
}

#[test]
fn project_scope_hooks_drop_on_every_host_without_emitting_a_hook_file() {
    let project = flat_project(
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"./scripts/session-log.sh"}]}]}}"#,
    );
    let built = project.run(&["build", "--out", "out"]);
    succeeded(&built, "flat build");
    assert_one_project_drop_per_host(&stderr(&built));
    let emitted = snapshot(&project.root().join("out"));
    assert!(
        emitted.keys().all(|path| !path.contains("hooks")),
        "{:?}",
        emitted.keys().collect::<Vec<_>>()
    );
    let linted = project.run(&["lint"]);
    succeeded(&linted, "flat lint");
    assert_one_project_drop_per_host(&stderr(&linted));
}

#[test]
fn project_scope_routes_are_unread_on_every_host() {
    let project = flat_project(
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"./scripts/session-log.sh","targets":{"codex":{"drop":true},"claude-code":{"event":"AfterEverything"}}}]}]}}"#,
    );
    let linted = project.run(&["lint"]);
    succeeded(&linted, "flat lint");
    let log = stderr(&linted);
    for (rule, host) in [("WLC003", "codex"), ("WLC005", "claude-code")] {
        let pointer = format!("/hooks/SessionStart/0/hooks/0/targets/{host}");
        let lines = unread_lines(&log, rule, &pointer);
        assert_eq!(lines.len(), 1, "{rule} {host}\n{log}");
        let rest = lines[0].replace(&pointer, "");
        assert!(
            rest.contains("hooks/hooks.json") && rest.contains(host),
            "{rule} names hooks.json and {host} outside the pointer\n{log}"
        );
    }
    assert!(notice_lines(&log).is_empty(), "{log}");
    assert!(!log.contains("[WLH006 "), "{log}");
}

#[test]
fn tokens_validates_hook_sources_but_reports_no_hook_rows() {
    let project = Collection::new(BOTH, "");
    project.plugin(
        "memo",
        REPLACE_SAME,
        &["frontmatter-normalize.sh", "patch-normalize.sh"],
    );
    project.write(
        "plugins/memo/skills/review.md",
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    );
    let counted = project.run(&["tokens"]);
    succeeded(&counted, "tokens");
    let rows = stdout(&counted);
    assert!(rows.contains("review"), "{rows}");
    assert!(
        rows.lines()
            .all(|line| !line.contains("(hook)") && !line.trim_start().starts_with("[memo] hooks")),
        "{rows}"
    );

    project.write(MEMO_HOOKS, r#"{"hooks": {"Stop": {}}}"#);
    let broken = project.run(&["tokens"]);
    failed(&broken, "tokens over malformed hooks");
    assert!(stderr(&broken).contains(MEMO_HOOKS), "{}", log(&broken));
}

/// A well-formed source Codex cannot represent still counts: tokens never translates hooks.
#[test]
fn tokens_does_not_translate_hooks_for_a_host() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", CODEX_REJECTIONS[0].1, &["notify.sh"]);
    project.write(
        "plugins/memo/skills/review.md",
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    );
    for args in [&["tokens"][..], &["tokens", "--target", "codex"]] {
        let counted = project.run(args);
        succeeded(&counted, &format!("{args:?}"));
        assert!(stdout(&counted).contains("review"), "{}", log(&counted));
        let log = stderr(&counted);
        assert!(!log.contains("[WLH006 "), "{args:?}\n{log}");
        assert!(!log.contains("WLH005 hook-route"), "{args:?}\n{log}");
    }
}
