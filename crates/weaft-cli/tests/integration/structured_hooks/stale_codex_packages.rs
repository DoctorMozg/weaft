use super::*;

/// A plugin filter is resolved before empty-hook pruning: a selected plugin whose hooks drop
/// still owns its stale output, and an all-dropped plugin remains selectable.
#[test]
fn plugin_filter_keeps_selected_plugins_whose_hooks_drop() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    project.plugin("quiet", QUIET, &["quiet.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "first build");
    let claude_tree = snapshot(&project.root().join("out/claude-code"));
    assert!(
        claude_tree.contains_key(MEMO_HOOKS),
        "the first build left the hook that becomes stale: {:?}",
        claude_tree.keys().collect::<Vec<_>>()
    );

    project.write(MEMO_HOOKS, ROUTED_MEMO);
    let built = project.run(&["build", "--plugin", "memo", "--out", "out"]);
    failed(&built, "filtered build over stale hook output");
    assert_containment_error(&built, "claude-code", "claude-code/plugins/memo", true);
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        claude_tree
    );
    let codex = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
    assert!(
        codex.contains("\"timeout\": 25"),
        "later clean host publishes\n{codex}"
    );

    let preview = project.run(&["preview", "--plugin", "quiet", "--target", "codex"]);
    succeeded(&preview, "preview of the all-dropped plugin");
    assert_empty_results(&stderr(&preview), &["quiet"], &["codex"], "preview");
    let linted = project.run(&["lint", "--plugin", "quiet"]);
    succeeded(&linted, "lint of the all-dropped plugin");
    assert_empty_results(&stderr(&linted), &["quiet"], &HOSTS, "lint");

    let fresh = project.run(&["build", "--plugin", "quiet", "--out", "out-quiet"]);
    succeeded(&fresh, "fresh build of the all-dropped plugin");
    assert_empty_results(&stderr(&fresh), &["quiet"], &HOSTS, "fresh build");
    for host in HOSTS {
        assert!(
            !project.exists(&format!("out-quiet/{host}/plugins/quiet")),
            "{host}: an all-dropped plugin emits no package"
        );
    }
}

/// Codex is the withheld host: its hooks-only package leaves the Codex plan while Claude Code,
/// earlier in registry order, publishes the new bytes and is not rolled back.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "checks the withheld and the published host on one fixture"
)]
fn stale_codex_package_withholds_codex_after_claude_code_publishes() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    succeeded(
        &project.run(&["build", "--out", "out", "--sourcemap"]),
        "first build",
    );
    let manifest: Value =
        serde_json::from_slice(&project.read(&manifest_path("codex", "memo"))).unwrap();
    assert_eq!(
        manifest["hooks"], "./hooks/hooks.json",
        "the prior Codex package points at its hooks"
    );
    let codex_tree = snapshot(&project.root().join("out/codex"));
    let codex_sidecar = project.read("out/.weaft/codex.sourcemap.json");
    let claude_sidecar = project.read(CLAUDE_SIDECAR);

    project.write(
        MEMO_HOOKS,
        retimed(MEMO).replace(
            r#""timeout":25"#,
            r#""timeout":25,"targets":{"codex":{"drop":true}}"#,
        ),
    );
    let built = project.run(&["build", "--out", "out", "--sourcemap"]);
    failed(&built, "build over a stale Codex package");
    assert_containment_error(&built, "codex", "codex/plugins/memo", true);
    let build_log = stderr(&built);
    assert_notices(
        &build_log,
        &[Notice {
            host: "codex",
            event: "SessionStart",
            matcher: None,
            pointer: "/hooks/SessionStart/0/hooks/0",
            outcome: Outcome::Withdrawn,
        }],
        &HOSTS,
        "withheld build",
    );
    assert_empty_results(&build_log, &["memo"], &["codex"], "withheld build");
    assert_eq!(snapshot(&project.root().join("out/codex")), codex_tree);
    assert_eq!(
        project.read("out/.weaft/codex.sourcemap.json"),
        codex_sidecar,
        "the withheld host keeps its sidecar"
    );
    assert_eq!(
        text(&project.read(&format!("out/claude-code/{MEMO_HOOKS}"))),
        retimed(MEMO_EMITTED),
        "the earlier clean host keeps its new bytes"
    );
    let sidecar_bytes = project.read(CLAUDE_SIDECAR);
    assert_ne!(
        sidecar_bytes, claude_sidecar,
        "the earlier clean host publishes a new sidecar"
    );
    let sidecar: Value = serde_json::from_slice(&sidecar_bytes).unwrap();
    let memo: Vec<_> = sidecar["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["path"] == MEMO_HOOKS)
        .collect();
    assert_eq!(memo.len(), 1, "{sidecar}");
    assert_eq!(
        memo[0]["fnv1a64"],
        weaft_hosts::sourcemap::fnv1a64_hex(retimed(MEMO_EMITTED).as_bytes()),
        "the sidecar hashes the new hook bytes\n{sidecar}"
    );
}
