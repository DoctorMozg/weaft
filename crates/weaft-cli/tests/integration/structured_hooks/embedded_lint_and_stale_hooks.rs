use super::*;

/// Codex-only replacements whose commands use the `${PLUGIN_ROOT}` alias and a bare relative path.
const CODEX_ROOTS: &str = r#""PostToolUse":[{"matcher":"AskUserQuestion","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-brief.sh","timeout":20,"targets":{"codex":{"replace":{"event":"UserPromptSubmit","handler":{"type":"command","command":"\"${PLUGIN_ROOT}\"/shared/alias-tool","timeout":20}}}}},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-brief.sh","timeout":20,"targets":{"codex":{"replace":{"event":"UserPromptSubmit","handler":{"type":"command","command":"shared/relative-tool","timeout":20}}}}}]}]"#;

/// Scripts each host's WLH002 must name once; Claude Code keeps the authored executable commands.
const EMBEDDED_WLH002: [(&str, &[&str]); 2] = [
    ("claude-code", &["shared/brief-tool", "scripts/absent.sh"]),
    (
        "codex",
        &[
            "shared/brief-tool",
            "scripts/absent.sh",
            "shared/alias-tool",
        ],
    ),
];

fn memo_findings<'a>(log: &'a str, code: &str, host: &str) -> Vec<&'a str> {
    let marker = format!("[{code} ");
    log.lines()
        .filter(|line| line.contains(&marker) && line.contains(host) && line.contains(MEMO_HOOKS))
        .collect()
}

/// The Claude Code drop `ROUTED_MEMO` declares.
const STALE_DROP: Notice = Notice {
    host: "claude-code",
    event: "SessionStart",
    matcher: None,
    pointer: "/hooks/SessionStart/0/hooks/0",
    outcome: Outcome::Withdrawn,
};

/// Publish `memo`, then drop its only hook on Claude Code and rebuild over the same `--out`.
/// Translation still succeeds (route notice and empty advisory), but the stale hook withholds
/// Claude Code with no side effects, while Codex and the destination-free commands proceed and
/// still carry `surviving`, a Claude Code path the new plan keeps.
fn assert_stale_reuse_withheld(project: &Collection, destination: &str, surviving: &str) {
    succeeded(
        &project.run(&["build", "--out", "out", "--sourcemap"]),
        "first build",
    );
    let claude_tree = snapshot(&project.root().join("out/claude-code"));
    let sidecar = project.read(CLAUDE_SIDECAR);
    assert!(
        matches!(claude_tree.get(MEMO_HOOKS), Some(Node::File(bytes)) if bytes.as_slice() == MEMO_EMITTED.as_bytes()),
        "the first build left the hook that becomes stale: {:?}",
        claude_tree.keys().collect::<Vec<_>>()
    );

    project.write(MEMO_HOOKS, ROUTED_MEMO);
    let built = project.run(&["build", "--out", "out", "--sourcemap"]);
    failed(&built, "build over stale hook output");
    assert_containment_error(&built, "claude-code", destination, true);
    let build_log = stderr(&built);
    assert_notices(&build_log, &[STALE_DROP], &HOSTS, "withheld build");
    assert_empty_results(&build_log, &["memo"], &["claude-code"], "withheld build");
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        claude_tree
    );
    assert_eq!(
        project.read(CLAUDE_SIDECAR),
        sidecar,
        "the withheld host keeps its sidecar"
    );
    let codex = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
    assert!(
        codex.contains("\"timeout\": 25"),
        "later clean host publishes\n{codex}"
    );

    let preview = project.run(&["preview", "--target", "claude-code"]);
    succeeded(&preview, "preview");
    assert!(!stdout(&preview).contains(MEMO_HOOKS), "{}", log(&preview));
    assert!(
        preview_body(&stdout(&preview), surviving).is_some(),
        "preview renders {surviving}\n{}",
        log(&preview)
    );
    succeeded(&project.run(&["lint"]), "lint");
    succeeded(
        &project.run(&["build", "--zip", "--target", "claude-code", "--out", "out"]),
        "ZIP",
    );
    let archive = read_stored_zip(&project.root().join("out/claude-code.zip"));
    assert!(
        archive.keys().all(|name| !name.contains(MEMO_HOOKS)),
        "{:?}",
        archive.keys()
    );
    assert!(
        archive.contains_key(surviving),
        "ZIP carries {surviving}: {:?}",
        archive.keys()
    );
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        claude_tree
    );
}

#[test]
fn embedded_lint_checks_emitted_hook_scripts_and_commands_on_both_hosts() {
    let source = format!(
        r#"{{"hooks":{{"SessionStart":[{{"hooks":[{{"type":"command","command":"\"${{CLAUDE_PLUGIN_ROOT}}\"/scripts/session-brief.sh","timeout":20}},{{"type":"command","command":"\"${{CLAUDE_PLUGIN_ROOT}}\"/shared/brief-tool","timeout":20}},{{"type":"command","command":"\"${{CLAUDE_PLUGIN_ROOT}}\"/scripts/absent.sh","timeout":20}},{{"type":"command","command":"bash ${{CLAUDE_PLUGIN_ROOT}}/scripts/session-brief.sh","timeout":20}}]}}],{CODEX_ROOTS}}}}}"#
    );
    let project = Collection::new(BOTH, "");
    project.plugin("memo", &source, &["session-brief.sh"]);
    // Outside scripts/ and without a .sh suffix, so these ship 0644.
    for tool in ["brief-tool", "alias-tool", "relative-tool"] {
        project.write(&format!("plugins/memo/shared/{tool}"), SCRIPT);
    }
    let linted = project.run(&["lint"]);
    succeeded(&linted, "lint");
    let log = stderr(&linted);
    for (host, scripts) in EMBEDDED_WLH002 {
        let rule = |code: &str| memo_findings(&log, code, host);
        let not_executable = rule("WLH002");
        assert_eq!(not_executable.len(), scripts.len(), "{host}\n{log}");
        for script in scripts {
            assert_eq!(
                not_executable
                    .iter()
                    .filter(|line| line.contains(script))
                    .count(),
                1,
                "{host}: WLH002 for {script}\n{log}"
            );
        }
        assert!(
            not_executable
                .iter()
                .all(|line| !line.contains("session-brief")),
            "{log}"
        );
        assert_eq!(
            rule("WLH003").len(),
            1,
            "{host}: unquoted plugin root\n{log}"
        );
        assert!(rule("WLH001").is_empty(), "{host}\n{log}");
    }
    // An unqualified relative command has no verified Codex root, so nothing claims its script.
    assert!(
        log.lines()
            .all(|line| !(line.contains("relative-tool") && line.contains("codex"))),
        "{log}"
    );
}

#[test]
fn embedded_lint_uses_the_emitted_inventory_for_hook_dependencies() {
    let project = Collection::new(BOTH, "");
    let source = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"node -e \"require(path.join(process.env.CLAUDE_PLUGIN_ROOT, process.argv[1]))\" scripts/check.js"}]}]}}"#;
    project.plugin("memo", source, &[]);
    project.write(
        "plugins/memo/scripts/check.js",
        "const packaged = require('./packaged');\nrequire('../private/unshipped');\n",
    );
    project.write("plugins/memo/scripts/packaged.js", "module.exports = {};\n");
    project.write(
        "plugins/memo/private/unshipped.js",
        "module.exports = {};\n",
    );
    let linted = project.run(&["lint"]);
    succeeded(&linted, "lint");
    let log = stderr(&linted);
    for host in HOSTS {
        let missing = memo_findings(&log, "WLH002", host);
        assert_eq!(missing.len(), 1, "{host}\n{log}");
        assert!(missing[0].contains("../private/unshipped"), "{log}");
    }
}

#[test]
fn embedded_lint_reports_computed_hook_commands_under_the_authoring_profile() {
    // The second handler runs a 0644 tool, so every lint run shows the hook was checked.
    let source = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"bash \"$(dirname \"$0\")/scripts/session-brief.sh\"","timeout":20},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/shared/brief-tool","timeout":20}]}]}}"#;
    for (config, expected) in [("", 0), ("lint: {profiles: [authoring]}\n", 1)] {
        let project = Collection::new(BOTH, config);
        project.plugin("memo", source, &["session-brief.sh"]);
        project.write("plugins/memo/shared/brief-tool", SCRIPT);
        let linted = project.run(&["lint"]);
        succeeded(&linted, &format!("lint {config:?}"));
        let lint_log = stderr(&linted);
        for host in HOSTS {
            let not_executable = memo_findings(&lint_log, "WLH002", host);
            assert_eq!(
                not_executable.len(),
                1,
                "{host}, config {config:?}\n{lint_log}"
            );
            assert!(
                not_executable[0].contains("shared/brief-tool"),
                "{host}, config {config:?}\n{lint_log}"
            );
        }
        let preview = project.run(&["preview", "--target", "codex"]);
        assert!(
            preview_body(&stdout(&preview), MEMO_HOOKS)
                .is_some_and(|body| body.contains("dirname")),
            "{}",
            log(&preview)
        );
        for host in HOSTS {
            let computed = lint_log
                .lines()
                .filter(|line| {
                    line.contains("[WLH003 ")
                        && line.contains(host)
                        && line.contains(MEMO_HOOKS)
                        && line.contains("computes a hook script path at runtime")
                })
                .count();
            assert_eq!(computed, expected, "{host}, config {config:?}\n{lint_log}");
        }
    }
}

/// `memo` is hooks-only, so its whole package leaves the new plan; `handoff` keeps the index live.
#[test]
fn deliberate_all_dropped_reuse_withholds_the_stale_host_but_not_preview_lint_or_zip() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    // The package is gone, so the report may name its directory or the hook inside it.
    assert_stale_reuse_withheld(
        &project,
        "claude-code/plugins/memo",
        "plugins/handoff/hooks/hooks.json",
    );
}

/// Claude Code loads `hooks/hooks.json` implicitly, so a leftover hook in a package that still
/// ships (here through a skill) would stay live.
#[test]
fn stale_hook_in_a_surviving_package_withholds_the_host() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    add_skill(&project, "memo");
    assert_stale_reuse_withheld(
        &project,
        &format!("claude-code/{MEMO_HOOKS}"),
        "plugins/memo/skills/recall/SKILL.md",
    );
}
