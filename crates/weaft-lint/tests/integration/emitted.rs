//! Lint the compiler's output layout through the standalone CLI.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::Project;

use predicates::prelude::*;

use serde_json::{Value, json};

const INVALID_SKILL: &str = "---\ndescription: @review\n---\nReview code.\n";

const AGENT: &str = "---\nname: review\ndescription: Review code\n---\nReview code.\n";

/// Inspect the v1 inventory and findings through the public command.
fn scan(tree: &Project, host: &str, code: i32) -> Value {
    let output = tree
        .cmd()
        .args(["--format", "json", "--emitted", host, "out"])
        .assert()
        .code(code);
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

/// Check the exact skipped paths and require a reason for each.
fn skipped_paths(result: &Value) -> Vec<&str> {
    result["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            assert!(!file["reason"].as_str().unwrap().trim().is_empty());
            file["path"].as_str().unwrap()
        })
        .collect()
}

#[test]
fn claude_layout_checks_only_matrix_paths_and_reports_skips() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("out/CLAUDE.md", "Project instructions.\n");
    tree.file("out/agents/review.md", AGENT);
    tree.file("out/skills/review/SKILL.md", INVALID_SKILL);
    tree.file("out/skills/deep/review/SKILL.md", INVALID_SKILL);
    tree.file("out/skills/review/assets/sample.md", INVALID_SKILL);
    tree.file("out/agents/nested/review.md", AGENT);
    tree.file("out/prefix/skills/review/SKILL.md", INVALID_SKILL);
    tree.file("out/.claude/skills/review/SKILL.md", INVALID_SKILL);
    tree.file("out/.mcp.json", "{}");
    tree.file("out/.claude/settings.json", "{}");
    tree.file("out/plugins/review/skills/review/SKILL.md", INVALID_SKILL);

    let result = scan(&tree, "claude-code", 0);

    assert_eq!(
        result["files_checked"],
        json!([
            {"path": ".claude/settings.json", "kind": "host-settings"},
            {"path": "CLAUDE.md", "kind": "claude-memory"},
            {"path": "agents/review.md", "kind": "claude-subagent"},
            {"path": "skills/review/SKILL.md", "kind": "claude-skill"}
        ])
    );
    assert_eq!(
        skipped_paths(&result),
        [".mcp.json", "plugins/review/skills/review/SKILL.md"]
    );
    let findings = result["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0]["rule"], "WLS004");
    assert_eq!(findings[0]["path"], "skills/review/SKILL.md");
    assert_eq!(findings[0]["host"], "claude-code");
}

#[test]
fn cursor_and_agents_md_classify_their_own_output() {
    let tree = Project::new();
    tree.file(
        "out/rules/review.mdc",
        "---\ndescription: Review code\n---\nReview code.\n",
    );
    tree.file("out/rules/.mdc", INVALID_SKILL);
    tree.file("out/agents/review.md", AGENT);
    tree.file("out/AGENTS.md", "# Instructions\n\n## Review skill\n");

    let cursor = scan(&tree, "cursor", 0);
    assert_eq!(
        cursor["files_checked"],
        json!([
            {"path": "agents/review.md", "kind": "cursor-agent"},
            {"path": "rules/review.mdc", "kind": "cursor-rule"}
        ])
    );

    let agents_md = scan(&tree, "agents-md", 0);
    assert_eq!(
        agents_md["files_checked"],
        json!([
            {"path": "AGENTS.md", "kind": "agents-md"}
        ])
    );
}

#[test]
fn emitted_antigravity_uses_manifest_paths_without_a_valid_schema() {
    let tree = Project::new();
    tree.file(
        "out/.agents/rules/review.md",
        "---\ntrigger: always_on\n---\nReview the files.\n",
    );
    let manifests = [
        ("bare/plugin.json", "bare"),
        ("vendor/.antigravity-plugin/plugin.json", "vendor"),
    ];
    for (manifest, name) in manifests {
        tree.file(
            &format!("out/plugins/{manifest}"),
            json!({"$schema": "https://example.invalid/plugin.json", "name": name}).to_string(),
        );
    }
    for path in [
        "bare/agents/review.md",
        "bare/agents/second/agent.md",
        "bare/skills/review/SKILL.md",
        "vendor/agents/review.md",
        "unrelated/agents/review.md",
        "bare/examples/agents/review.md",
    ] {
        tree.file(&format!("out/plugins/{path}"), AGENT);
    }
    for path in [
        "bare/hooks.json",
        "vendor/hooks.json",
        "unrelated/hooks.json",
        "bare/examples/hooks.json",
        "bare/hooks/hooks.json",
    ] {
        tree.file(&format!("out/plugins/{path}"), "{}");
    }

    let result = scan(&tree, "antigravity", 0);
    assert_eq!(
        result["files_checked"],
        json!([
            {"path": ".agents/rules/review.md", "kind": "antigravity-rule"},
            {"path": "plugins/bare/agents/review.md", "kind": "antigravity-agent"},
            {"path": "plugins/bare/agents/second/agent.md", "kind": "antigravity-agent"},
            {"path": "plugins/bare/hooks.json", "kind": "hook-config"},
            {"path": "plugins/bare/plugin.json", "kind": "plugin-manifest"},
            {"path": "plugins/bare/skills/review/SKILL.md", "kind": "agent-skill"},
            {"path": "plugins/vendor/.antigravity-plugin/plugin.json", "kind": "plugin-manifest"},
            {"path": "plugins/vendor/agents/review.md", "kind": "antigravity-agent"},
            {"path": "plugins/vendor/hooks.json", "kind": "hook-config"}
        ]),
        "{result}"
    );
    assert_eq!(
        skipped_paths(&result),
        [
            "plugins/bare/examples/agents/review.md",
            "plugins/bare/examples/hooks.json",
            "plugins/bare/hooks/hooks.json",
            "plugins/unrelated/agents/review.md",
            "plugins/unrelated/hooks.json"
        ]
    );
}

#[test]
fn emitted_antigravity_ignores_nested_manifest_samples() {
    let tree = Project::new();
    for manifest in [
        "plugins/review/plugin.json",
        "plugins/review/skills/review/.antigravity-plugin/plugin.json",
        "plugins/review/skills/review/plugin.json",
        "plugins/unrelated/examples/plugin.json",
    ] {
        tree.file(&format!("out/{manifest}"), r#"{"name":"review"}"#);
    }
    tree.file("out/plugins/review/skills/review/SKILL.md", AGENT);
    tree.file("out/plugins/unrelated/examples/agents/review.md", AGENT);
    tree.file("out/plugins/unrelated/examples/hooks.json", "{}");

    let result = scan(&tree, "antigravity", 0);
    assert_eq!(
        result["files_checked"],
        json!([
            {"path": "plugins/review/plugin.json", "kind": "plugin-manifest"},
            {"path": "plugins/review/skills/review/SKILL.md", "kind": "agent-skill"},
        ]),
        "{result}"
    );
    assert_eq!(
        skipped_paths(&result),
        [
            "plugins/review/skills/review/.antigravity-plugin/plugin.json",
            "plugins/review/skills/review/plugin.json",
            "plugins/unrelated/examples/agents/review.md",
            "plugins/unrelated/examples/hooks.json",
            "plugins/unrelated/examples/plugin.json",
        ]
    );
}

#[test]
fn emitted_antigravity_hooks_check_package_relative_scripts_on_disk() {
    let tree = Project::new();
    let hook = "plugins/review/hooks.json";
    tree.file(
        "out/.agents/rules/review.md",
        "---\ntrigger: always_on\n---\nReview the files.\n",
    );
    tree.file("out/plugins/review/plugin.json", r#"{"name":"review"}"#);
    tree.file(
        "out/plugins/review/scripts/existing.sh",
        "#!/bin/sh\nexit 0\n",
    );
    tree.file(
        &format!("out/{hook}"),
        json!({"review": {"SessionStart": [
            {"type": "command", "command": "bash ./scripts/existing.sh"},
            {"type": "command", "command": "bash ./scripts/missing.sh"}
        ]}})
        .to_string(),
    );

    let result = scan(&tree, "antigravity", 0);
    let scripts: Vec<_> = result["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["rule"] == "WLH002")
        .collect();
    assert_eq!(scripts.len(), 1, "{result}");
    assert_eq!(scripts[0]["path"], hook, "{result}");
    assert_eq!(scripts[0]["host"], "antigravity", "{result}");
    let reason = scripts[0]["message"].as_str().unwrap();
    assert!(
        reason.contains("plugins/review/scripts/missing.sh") && reason.contains("is missing"),
        "{result}"
    );
}

#[test]
fn emitted_claude_codex_and_cursor_keep_nested_package_hooks() {
    let tree = Project::new();
    let hooks = "plugins/review/hooks/hooks.json";
    tree.file(&format!("out/{hooks}"), r#"{"hooks":{}}"#);
    tree.file("out/plugins/review/hooks.json", r#"{"hooks":{}}"#);
    let hosts = [
        ("claude-code", ".claude-plugin", r#"{"name":"review"}"#),
        (
            "codex",
            ".codex-plugin",
            r#"{"name":"review","hooks":"./hooks/hooks.json"}"#,
        ),
        ("cursor", ".cursor-plugin", r#"{"name":"review"}"#),
    ];
    for (_, vendor, contents) in hosts {
        tree.file(
            &format!("out/plugins/review/{vendor}/plugin.json"),
            contents,
        );
    }
    for (host, vendor, _) in hosts {
        let result = scan(&tree, host, 0);
        assert_eq!(
            result["files_checked"],
            json!([
                {"path": format!("plugins/review/{vendor}/plugin.json"), "kind": "plugin-manifest"},
                {"path": hooks, "kind": "hook-config"}
            ]),
            "{host}: {result}"
        );
        assert!(
            skipped_paths(&result).contains(&"plugins/review/hooks.json"),
            "{result}"
        );
    }
}

#[test]
fn emitted_codex_respects_its_custom_hook_manifest_pointer() {
    let tree = Project::new();
    let manifest = "plugins/review/.codex-plugin/plugin.json";
    let custom = "plugins/review/custom/lifecycle.json";
    let default = "plugins/review/hooks/hooks.json";
    tree.file(
        &format!("out/{manifest}"),
        r#"{"name":"review","hooks":"./custom/lifecycle.json"}"#,
    );
    for path in [custom, default] {
        tree.file(&format!("out/{path}"), r#"{"hooks":{}}"#);
    }

    let result = scan(&tree, "codex", 0);
    assert_eq!(
        result["files_checked"],
        json!([
            {"path": manifest, "kind": "plugin-manifest"},
            {"path": custom, "kind": "hook-config"}
        ]),
        "{result}"
    );
    assert_eq!(skipped_paths(&result), [default]);
}

// APFS rejects non-UTF-8 file names with EILSEQ, so the tree cannot be built on macOS.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn invalid_utf8_filenames_cannot_hide_valid_files_or_legacy_errors() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let tree = Project::new();
    let valid = ".pi/agents/tool�.md";
    tree.file(&format!("out/{valid}"), AGENT);
    std::fs::write(
        tree.path()
            .join("out/.pi/agents")
            .join(OsStr::from_bytes(b"tool\xff.md")),
        AGENT,
    )
    .unwrap();
    let result = scan(&tree, "pi", 0);
    assert_eq!(
        result["files_checked"],
        json!([{"kind": "pi-agent", "path": valid}])
    );
    assert_eq!(skipped_paths(&result), [valid]);

    tree.file("out/agents/tool�.md", AGENT);
    std::fs::write(
        tree.path()
            .join("out/agents")
            .join(OsStr::from_bytes(b"tool\x80.md")),
        AGENT,
    )
    .unwrap();
    tree.cmd()
        .args(["--emitted", "claude-code", "out"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not valid UTF-8"));

    tree.dir("out/.codex/agents");
    std::fs::write(
        tree.path()
            .join("out/.codex/agents")
            .join(OsStr::from_bytes(b"tool\x80.toml")),
        [],
    )
    .unwrap();
    tree.cmd()
        .args(["--emitted", "codex", "out"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not valid UTF-8"));
}

#[test]
fn codex_uses_only_the_emitted_root_for_chain_files_and_layers() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "A".repeat(40_000));
    tree.file(".codex/config.toml", "project_doc_max_bytes = -1\n");
    tree.file("out/AGENTS.md", "Root instructions.\n");
    tree.file("out/.agents/skills/review/SKILL.md", AGENT);
    tree.file("out/.codex/agents/review.toml", "name = 'review'\n");

    let result = scan(&tree, "codex", 0);
    assert_eq!(
        result["files_checked"],
        json!([
            {"path": ".agents/skills/review/SKILL.md", "kind": "agent-skill"},
            {"path": "AGENTS.md", "kind": "agents-md"}
        ])
    );
    assert_eq!(result["findings"], json!([]));
    assert_eq!(skipped_paths(&result), [".codex/agents/review.toml"]);

    tree.file(
        "out/nested/.codex/config.toml",
        "project_doc_max_bytes = 8\n",
    );
    let result = scan(&tree, "codex", 1);
    let finding = &result["findings"][0];
    assert_eq!(result["findings"].as_array().unwrap().len(), 1);
    assert_eq!(finding["rule"], "WLB004");
    assert_eq!(finding["path"], "nested/.codex/config.toml");
    let help = finding["help"].as_str().unwrap();
    assert!(help.contains("Assumes a trusted project."), "{help}");
    assert!(help.contains("from the emitted directory"), "{help}");
    assert!(
        finding["message"]
            .as_str()
            .unwrap()
            .contains("truncated `AGENTS.md`")
    );
}

#[test]
fn codex_inventories_selected_nested_project_documents() {
    for (name, kind) in [
        ("AGENTS.md", "agents-md"),
        ("AGENTS.override.md", "agents-override"),
    ] {
        let tree = Project::new();
        let path = format!("nested/{name}");
        let file = format!("out/{path}");
        tree.file("out/.codex/config.toml", "project_doc_max_bytes = 6\n");
        let inventory = json!([{"path": path, "kind": kind}]);

        tree.file(&file, "within");
        let clean = scan(&tree, "codex", 0);
        assert_eq!(clean["files_checked"], inventory);
        assert_eq!(clean["findings"], json!([]));

        tree.file(&file, "oversized");
        let over = scan(&tree, "codex", 1);
        assert_eq!(over["files_checked"], inventory);
        assert_eq!(over["findings"].as_array().unwrap().len(), 1);
        assert_eq!(over["findings"][0]["rule"], "WLB004");
        assert_eq!(over["findings"][0]["path"], path);
    }
}

#[test]
fn emitted_codex_doc_kinds_ignore_native_layout_prefixes() {
    let tree = Project::new();
    tree.file("out/.claude/agents/AGENTS.md", "first");
    tree.file("out/.claude/commands/AGENTS.override.md", "second");
    tree.file("out/.claude/rules/AGENTS.md", "third");

    let result = scan(&tree, "codex", 0);
    assert_eq!(
        result["files_checked"],
        json!([
            {"path": ".claude/agents/AGENTS.md", "kind": "agents-md"},
            {"path": ".claude/commands/AGENTS.override.md", "kind": "agents-override"},
            {"path": ".claude/rules/AGENTS.md", "kind": "agents-md"}
        ])
    );
}

#[cfg(unix)]
#[test]
fn selected_codex_endpoint_stays_checked_when_an_ancestor_probe_fails() {
    let tree = Project::new();
    tree.symlink("out/AGENTS.md", "out/AGENTS.md");
    tree.file("out/nested/AGENTS.md", "local instructions");

    let result = scan(&tree, "codex", 1);
    assert_eq!(
        result["files_checked"],
        json!([{"path": "nested/AGENTS.md", "kind": "agents-md"}])
    );
    let findings = result["findings"].as_array().unwrap();
    assert!(findings.iter().any(|finding| {
        finding["rule"] == "WLX005"
            && finding["severity"] == "error"
            && finding["path"] == "nested/AGENTS.md"
    }));
}

#[cfg(unix)]
#[test]
fn codex_reads_the_target_of_an_emitted_instruction_link() {
    let tree = Project::new();
    tree.file("shared.md", "A".repeat(40_000));
    tree.symlink("out/AGENTS.md", "shared.md");

    let result = scan(&tree, "codex", 1);
    assert_eq!(result["findings"][0]["rule"], "WLB004");
    assert_eq!(result["findings"][0]["path"], "AGENTS.md");
}

#[test]
fn emitted_host_overrides_config_hosts_and_uses_invocation_config_rules() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.dir("caller");
    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = ['cursor']\n[rules]\nWLS004 = 'error'\n",
    );
    tree.file(
        "out/weaft-lint.toml",
        "version = 1\n[rules]\nWLS004 = 'off'\n",
    );
    tree.file("out/skills/review/SKILL.md", INVALID_SKILL);

    let output = tree
        .cmd()
        .current_dir(tree.path().join("caller"))
        .args(["--format", "json", "--emitted", "claude-code", "../out"])
        .assert()
        .code(1);
    let result: Value = serde_json::from_slice(&output.get_output().stdout).unwrap();
    assert_eq!(result["findings"][0]["rule"], "WLS004");
    assert_eq!(result["findings"][0]["host"], "claude-code");
    assert_eq!(result["findings"][0]["severity"], "error");
}

#[test]
fn unknown_emitted_hosts_report_tool_errors() {
    let tree = Project::new();
    tree.dir("out");

    let host = "not-a-host";
    let result = scan(&tree, host, 2);
    assert_eq!(
        result["error"]["message"], "unknown or unavailable emitted host \"not-a-host\"",
        "{result}"
    );
}

#[test]
fn opencode_checks_its_skill_and_subagent_layouts() {
    let tree = Project::new();
    tree.file("out/.opencode/skills/review/SKILL.md", INVALID_SKILL);
    tree.file("out/.opencode/agent/review.md", AGENT);
    tree.file("out/agents/review.md", AGENT);

    let result = scan(&tree, "opencode", 0);

    assert_eq!(
        result["files_checked"],
        json!([
            {"path": ".opencode/agent/review.md", "kind": "opencode-agent"},
            {"path": ".opencode/skills/review/SKILL.md", "kind": "opencode-skill"}
        ])
    );
    assert_eq!(result["findings"][0]["rule"], "WLS004");
    assert_eq!(result["findings"][0]["host"], "opencode");
}

#[test]
fn emitted_agents_md_does_not_run_the_configured_codex_rules() {
    let tree = Project::new();
    tree.file("weaft-lint.toml", "version = 1\nhosts = ['codex']\n");
    tree.file("out/AGENTS.md", "A".repeat(40_000));

    let result = scan(&tree, "agents-md", 0);

    assert_eq!(
        result["files_checked"],
        json!([
            {"path": "AGENTS.md", "kind": "agents-md"}
        ])
    );
    assert_eq!(result["findings"], json!([]));
}

#[cfg(unix)]
#[test]
fn codex_does_not_follow_config_links_outside_the_emitted_root() {
    let tree = Project::new();
    tree.file(".codex/config.toml", "project_doc_max_bytes = 2\n");
    tree.file("out/AGENTS.md", "Instructions.\n");
    tree.symlink("out/nested/.codex/config.toml", ".codex/config.toml");
    tree.file("out/nested/AGENTS.md", "Nested instructions.\n");

    let result = scan(&tree, "codex", 0);
    assert_eq!(result["findings"], json!([]));

    tree.symlink("out/.codex", ".codex");
    let result = scan(&tree, "codex", 0);
    assert_eq!(result["findings"], json!([]));
}

#[test]
fn skipped_toml_agents_contribute_bytes_without_anchoring_findings() {
    let tree = Project::new();
    tree.file(
        "out/.codex/config.toml",
        "project_doc_max_bytes = 5\nproject_doc_fallback_filenames = ['review.toml', 'notes.md']\n",
    );
    tree.file("out/.codex/agents/review.toml", "name = 'review'\n");

    let skipped_only = scan(&tree, "codex", 0);
    assert_eq!(skipped_only["files_checked"], json!([]));
    assert_eq!(skipped_only["findings"], json!([]));
    assert_eq!(skipped_paths(&skipped_only), [".codex/agents/review.toml"]);

    let descendant = ".codex/agents/nested/notes.md";
    tree.file(&format!("out/{descendant}"), "abc");
    let result = scan(&tree, "codex", 1);

    assert_eq!(result["findings"].as_array().unwrap().len(), 1);
    assert_eq!(result["findings"][0]["rule"], "WLB004");
    assert_eq!(result["findings"][0]["path"], descendant);
    let message = result["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains(".codex/agents/review.toml"), "{message}");
    assert_eq!(
        result["files_checked"],
        json!([{"path": descendant, "kind": "prompt"}])
    );
    assert_eq!(skipped_paths(&result), [".codex/agents/review.toml"]);
}

#[cfg(unix)]
#[test]
fn unsupported_links_are_skipped_even_when_their_targets_cannot_be_resolved() {
    let tree = Project::new();
    let toml = ".codex/agents/review.toml";
    let link = format!("out/{toml}");
    tree.symlink(&link, &link);
    tree.symlink("out/.mcp.json", "out/.mcp.json");

    let claude = scan(&tree, "claude-code", 0);
    assert_eq!(skipped_paths(&claude), [".mcp.json"]);
    assert_eq!(claude["findings"], json!([]));

    let codex = scan(&tree, "codex", 0);
    assert_eq!(skipped_paths(&codex), [toml]);
    assert_eq!(codex["findings"], json!([]));

    tree.file(
        "out/.codex/config.toml",
        "project_doc_fallback_filenames = ['review.toml', 'notes.md']\n",
    );
    let descendant = ".codex/agents/nested/notes.md";
    tree.file(&format!("out/{descendant}"), "local instructions");
    let codex = scan(&tree, "codex", 1);
    assert_eq!(skipped_paths(&codex), [toml]);
    assert_eq!(
        codex["files_checked"],
        json!([{"path": descendant, "kind": "prompt"}])
    );
    let findings = codex["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["rule"], "WLX005");
    assert_eq!(findings[0]["severity"], "error");
    assert_eq!(findings[0]["path"], descendant);
    let message = findings[0]["message"].as_str().unwrap();
    assert!(message.contains(toml), "{message}");
}

#[test]
fn text_and_github_summaries_report_unsupported_files() {
    let tree = Project::new();
    tree.file("out/.codex/agents/review.toml", "name = 'review'\n");

    for format in ["text", "github"] {
        tree.cmd()
            .args(["--format", format, "--emitted", "codex", "out"])
            .assert()
            .success()
            .stdout(predicate::str::contains(
                "skipped \".codex/agents/review.toml\": TOML agent lint is unsupported",
            ));
    }
}
