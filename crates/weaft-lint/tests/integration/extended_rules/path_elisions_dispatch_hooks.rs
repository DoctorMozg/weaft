use super::*;

const MARKET: &str = ".claude-plugin/marketplace.json";

fn marketplace(tree: &Project, entries: &Value) {
    tree.file(
        MARKET,
        json!({"name": "test-market", "owner": {"name": "Fixture"}, "plugins": entries})
            .to_string(),
    );
}

#[test]
fn parenthesized_relative_elisions_preserve_missing_root_warnings() {
    assert_native_and_emitted_references(
        concat!(
            "Compare `<PLUGIN_ROOT>/missing.md (./references/.../notes.md)`.\n",
            "Compare `${CLAUDE_SKILL_DIR}/references/missing.md (references/.../notes.md)`.\n",
            "Compare `<PLUGIN_ROOT>/terminal-neighbor.md (./references/...)`."
        ),
        &[
            "Local artifact reference `<PLUGIN_ROOT>/missing.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/missing.md (./references/.../notes.md)` does not exist",
            "Local artifact reference `${CLAUDE_SKILL_DIR}/references/missing.md` does not exist",
            "Local artifact reference `${CLAUDE_SKILL_DIR}/references/missing.md (references/.../notes.md)` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/terminal-neighbor.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/terminal-neighbor.md (./references/...)` does not exist",
        ],
    );
}

#[test]
fn ambiguous_code_spans_keep_concrete_path_warnings() {
    assert_native_and_emitted_references(
        concat!(
            "Read `<PLUGIN_ROOT>/v1.2 docs/missing.md`.\n",
            "Read `<PLUGIN_ROOT>/v1.2 docs/../../outside.md`.\n",
            "Read `<PLUGIN_ROOT>/v1.2 (references/missing.md)`.\n",
            "Read `<PLUGIN_ROOT>/v1.2 (references/../../outside.md)`.\n",
            "Compare `<PLUGIN_ROOT>/../before-implicit examples/.../notes.md`.\n",
            "Compare `<SKILL_DIR>/missing examples/.../notes.md`.\n",
            "Compare (`<PLUGIN_ROOT>/../parenthesized-escape examples/.../notes.md`).\n",
            "Compare (`<SKILL_DIR>/parenthesized-missing examples/.../notes.md`)."
        ),
        &[
            "Local artifact reference `<PLUGIN_ROOT>/v1.2 docs/missing.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/v1.2 docs/../../outside.md` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/v1.2 (references/missing.md)` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/v1.2 (references/../../outside.md)` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/../before-implicit` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/../before-implicit examples/.../notes.md` escapes its known root",
            "Local artifact reference `<SKILL_DIR>/missing` does not exist",
            "Local artifact reference `<SKILL_DIR>/missing examples/.../notes.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/../parenthesized-escape` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/../parenthesized-escape examples/.../notes.md` escapes its known root",
            "Local artifact reference `<SKILL_DIR>/parenthesized-missing` does not exist",
            "Local artifact reference `<SKILL_DIR>/parenthesized-missing examples/.../notes.md` does not exist",
        ],
    );
}

#[test]
fn ambiguous_elisions_keep_space_containing_path_warnings() {
    assert_native_and_emitted_references(
        concat!(
            "Read `<PLUGIN_ROOT>/v1.2 docs/missing.md (references/.../notes.md)`.\n",
            "Read `<PLUGIN_ROOT>/v1.2 docs/../../outside.md (references/.../notes.md)`.\n",
            "Read `references/missing.md (./examples/.../notes.md)`.\n",
            "Read `./references/../../../../outside.md (./examples/.../notes.md)`."
        ),
        &[
            "Local artifact reference `<PLUGIN_ROOT>/v1.2 docs/missing.md (references/.../notes.md)` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/v1.2 docs/../../outside.md (references/.../notes.md)` escapes its known root",
            "Local artifact reference `references/missing.md (./examples/.../notes.md)` does not exist",
            "Local artifact reference `./references/../../../../outside.md (./examples/.../notes.md)` escapes its known root",
        ],
    );
}

#[test]
fn emitted_punctuated_concrete_paths_still_warn() {
    let tree = repo();
    let path = "plugins/inspect/skills/check/SKILL.md";
    tree.file(
        "out/plugins/inspect/.claude-plugin/plugin.json",
        r#"{"name":"inspect"}"#,
    );
    prompt(
        &tree,
        &format!("out/{path}"),
        "check",
        "",
        concat!(
            "Read `<PLUGIN_ROOT>/shared/missing.md`!\n",
            "Read `<SKILL_DIR>/references/missing.md`!\n",
            "Where is `<PLUGIN_ROOT>/../outside.md`?\n",
            "Where is `<SKILL_DIR>/../outside.md`?"
        ),
    );

    let scan = lint(&tree, &["--emitted", "claude-code", "out"], 0);
    let actual = findings(&scan, "WLX006");
    let expected = [
        "Local artifact reference `<PLUGIN_ROOT>/shared/missing.md` does not exist",
        "Local artifact reference `<SKILL_DIR>/references/missing.md` does not exist",
        "Local artifact reference `<PLUGIN_ROOT>/../outside.md` escapes its known root",
        "Local artifact reference `<SKILL_DIR>/../outside.md` escapes its known root",
    ];
    assert_eq!(actual.len(), expected.len(), "{scan}");
    for message in expected {
        assert!(
            actual.iter().any(|item| {
                item["message"] == message
                    && item["path"] == path
                    && item["severity"] == "warning"
                    && item["host"] == "claude-code"
            }),
            "missing diagnostic {message}\n{scan}"
        );
    }
}

#[test]
fn concrete_root_marker_paths_still_warn_only_when_missing_or_escaping() {
    let tree = repo();
    let path = "plugins/inspect/skills/check/SKILL.md";
    plugin(&tree, "inspect", &json!({"name": "inspect"}));
    tree.file("plugins/inspect/shared/worker.md", "# Worker\n");
    tree.file(
        "plugins/inspect/skills/check/references/notes.md",
        "# Notes\n",
    );
    tree.file("plugins/outside.md", "# Outside the plugin\n");
    tree.file("plugins/inspect/skills/outside.md", "# Outside the skill\n");
    prompt(
        &tree,
        path,
        "check",
        "",
        concat!(
            "Read `<PLUGIN_ROOT>/shared/worker.md` and `<SKILL_DIR>/references/notes.md`.\n",
            "Read `<PLUGIN_ROOT>/shared/missing.md` and `<SKILL_DIR>/references/notes...draft.md`.\n",
            "Read `<PLUGIN_ROOT>/shared/..../worker.md`.\n",
            "Read `<PLUGIN_ROOT>/../outside.md` and `<SKILL_DIR>/../outside.md`."
        ),
    );

    let scan = lint(&tree, &[], 0);
    let actual = findings(&scan, "WLX006");
    let expected = [
        "Local artifact reference `<PLUGIN_ROOT>/shared/missing.md` does not exist",
        "Local artifact reference `<SKILL_DIR>/references/notes...draft.md` does not exist",
        "Local artifact reference `<PLUGIN_ROOT>/shared/..../worker.md` does not exist",
        "Local artifact reference `<PLUGIN_ROOT>/../outside.md` escapes its known root",
        "Local artifact reference `<SKILL_DIR>/../outside.md` escapes its known root",
    ];
    assert_eq!(actual.len(), expected.len(), "{scan}");
    for message in expected {
        assert!(
            actual.iter().any(|item| {
                item["message"] == message
                    && item["path"] == path
                    && item["severity"] == "warning"
                    && item["host"] == "claude-code"
            }),
            "missing diagnostic {message}\n{scan}"
        );
    }
}

#[test]
fn plugin_dispatch_resolves_marketplace_identity_and_component_names() {
    let tree = repo();
    let missing_declaration = "plugins/caller/agents/dispatch.md";
    let valid_dispatch = "plugins/declared/agents/dispatch.md";
    plugin(&tree, "caller", &json!({"name": "caller"}));
    plugin(&tree, "audit", &json!({"name": "review"}));
    plugin(&tree, "declared", &json!({"name": "declared"}));
    marketplace(
        &tree,
        &json!([
            {"name": "caller", "source": "./plugins/caller"},
            {"name": "audit", "source": "./plugins/audit"},
            {
                "name": "declared",
                "source": "./plugins/declared",
                "dependencies": [{"name": "audit"}]
            }
        ]),
    );
    prompt(
        &tree,
        "plugins/audit/agents/check.md",
        "check",
        "",
        "Review the files.",
    );
    for path in [missing_declaration, valid_dispatch] {
        prompt(
            &tree,
            path,
            "dispatch",
            "tools: [Read, 'Agent(review:check)']\n",
            "Delegate a file review.",
        );
    }
    let scan = lint(&tree, &[], 0);
    check_cases(&scan, &[("WLP016", missing_declaration, valid_dispatch)]);
    assert!(findings(&scan, "WLX007").is_empty(), "{scan}");
}

#[test]
fn dispatch_checks_only_known_namespaces_and_recognizes_builtin_agents() {
    let tree = repo();
    let path = "plugins/caller/agents/unknown.md";
    plugin(&tree, "caller", &json!({"name": "caller"}));
    prompt(
        &tree,
        "plugins/caller/agents/known.md",
        "known",
        "",
        "Review files.",
    );
    prompt(
        &tree,
        path,
        "unknown",
        "tools: [Read, 'Agent(caller:missing)', 'Agent(caller:known)', 'Agent(Explore)', 'Agent(external:unknown)']\n",
        "Delegate a file review.",
    );

    let scan = lint(&tree, &[], 0);
    let unknown = findings(&scan, "WLX007");
    assert_eq!(unknown.len(), 1, "{scan}");
    assert_eq!(unknown[0]["path"], path, "{scan}");
    assert_eq!(unknown[0]["severity"], "warning", "{scan}");
    assert!(
        unknown[0]["message"]
            .as_str()
            .unwrap()
            .contains("caller:missing"),
        "{scan}"
    );
}

#[test]
fn only_conflicting_local_entry_and_manifest_versions_warn_by_default() {
    let tree = repo();
    marketplace(
        &tree,
        &json!([
            {"name": "drift", "source": "./plugins/drift", "version": "1.0.0"},
            {"name": "match", "source": "./plugins/match", "version": "1.0.0"},
            {"name": "absent", "source": "./plugins/absent"},
            {"name": "external", "source": {"source": "github", "repo": "test/external"}, "version": "1.0.0"}
        ]),
    );
    for (dir, version) in [("drift", "2.0.0"), ("match", "1.0.0"), ("absent", "2.0.0")] {
        plugin(&tree, dir, &json!({"name": dir, "version": version}));
    }

    let scan = lint(&tree, &[], 0);
    let matches = findings(&scan, "WLP018");
    assert_eq!(matches.len(), 1, "{scan}");
    assert_eq!(matches[0]["severity"], "warning", "{scan}");
    let message = matches[0]["message"].as_str().unwrap();
    assert!(
        message.contains("1.0.0") && message.contains("2.0.0"),
        "{scan}"
    );
}

#[cfg(unix)]
#[test]
fn marketplace_symlinks_can_share_files_inside_the_marketplace() {
    let tree = repo();
    marketplace(
        &tree,
        &json!([{"name": "inspect", "source": "./plugins/inspect"}]),
    );
    plugin(&tree, "inspect", &json!({"name": "inspect"}));
    let broken = "plugins/inspect/references/broken.md";
    let shared = "plugins/inspect/references/shared.md";
    tree.file("shared/notes.md", "# Notes\n");
    tree.symlink(shared, "shared/notes.md");
    tree.symlink(broken, "shared/absent.md");

    let scan = lint(&tree, &[], 0);
    check_cases(&scan, &[("WLP017", broken, shared)]);
    assert_eq!(findings(&scan, "WLP017").len(), 1, "{scan}");
}

#[test]
fn hooks_check_malformed_matchers_and_statically_known_commands() {
    let tree = repo();
    let script = ".claude/hooks/safety.sh";
    tree.file(
        script,
        "#!/usr/bin/env bash\nset -euo pipefail\nyes | head -n 1\n",
    );
    hooks(
        &tree,
        &json!([
            {
                "matcher": "[",
                "hooks": [{"type": "command", "command": "true", "shell": "bash"}]
            },
            {
                "matcher": "Bash",
                "hooks": [
                    {"type": "command", "command": "bash", "args": ["${CLAUDE_PROJECT_DIR}/.claude/hooks/missing.sh"]},
                    {"type": "command", "command": "bash ${CLAUDE_PROJECT_DIR}/.claude/hooks/safety.sh", "shell": "bash"}
                ]
            }
        ]),
    );

    let scan = lint(&tree, &["--strict"], 0);
    let actual: Vec<_> = scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["rule"].as_str().unwrap(),
                item["severity"].as_str().unwrap(),
                item["host"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        actual,
        [
            ("WLH001", "warning", "claude-code"),
            ("WLH002", "warning", "claude-code"),
            ("WLH003", "warning", "claude-code"),
            ("WLH004", "warning", "claude-code"),
        ],
        "{scan}"
    );
}

#[test]
fn hooks_preserve_exec_arguments_powershell_and_guarded_pipelines() {
    let tree = repo();
    let script = ".claude/hooks/safety.sh";
    tree.file(
        ".claude/hooks/check with spaces.sh",
        "#!/bin/sh\nprintf 'ok\\n'\n",
    );
    tree.file(".claude/hooks/check.ps1", "Write-Output 'ok'\n");
    tree.file(
        script,
        "#!/usr/bin/env bash\nset -euo pipefail\nyes | head -n 1 || true\n",
    );
    hooks(
        &tree,
        &json!([
            {
                "matcher": "(?=Bash)Bash",
                "hooks": [
                    {"type": "command", "command": "bash", "args": ["${CLAUDE_PROJECT_DIR}/.claude/hooks/check with spaces.sh"]},
                    {"type": "command", "command": "bash", "args": ["${CLAUDE_PROJECT_DIR}/.claude/hooks/safety.sh"]},
                    {"type": "command", "command": "& \"$env:CLAUDE_PROJECT_DIR/.claude/hooks/check.ps1\"", "shell": "powershell"}
                ]
            }
        ]),
    );
    let clean = lint(&tree, &[], 0);
    assert!(
        clean["files_checked"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == SETTINGS),
        "{clean}"
    );
    for rule in ["WLH001", "WLH002", "WLH003", "WLH004"] {
        assert!(findings(&clean, rule).is_empty(), "{clean}");
    }
}
