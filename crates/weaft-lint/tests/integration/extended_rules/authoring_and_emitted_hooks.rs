use super::*;

const AUTHORING: &[&str] = &["--profile", "authoring"];

fn authoring_skills(tree: &Project, bad_skill: &str, clean_skill: &str) {
    tree.file(
        bad_skill,
        concat!(
            "---\nname: broken\ndescription: |\n  I review the <files>.\n---\n",
            "You MUST review every file.\n\n",
            "Follow AGENTS_GUIDELINES.md §19.\n\n",
            "Call AskUserQuestion with this question.\n\n",
            "```json\n{\"questions\":[{\"header\":\"Choose a review mode\",\"question\":\"Which mode?\"}]}\n```\n"
        ),
    );
    tree.file(
        ".claude/skills/broken/references/orphan.md",
        "# Unused notes\n",
    );
    prompt(
        tree,
        clean_skill,
        "clean",
        "argument-hint: '<files>'\nallowed-tools: AskUserQuestion\n",
        concat!(
            "Follow Step 19. See [notes](./references/used.md).\n\n",
            "The label is `MUST` or \"NEVER\".\n\n",
            "Call AskUserQuestion with this question.\n\n",
            "```json\n{\"questions\":[{\"header\":\"Review mode\",\"question\":\"Which mode?\"}]}\n```"
        ),
    );
    tree.file(".claude/skills/clean/references/used.md", "# Notes\n");
}

#[test]
fn authoring_is_opt_in_and_checks_literal_guideline_violations() {
    let tree = repo();
    let bad_skill = ".claude/skills/broken/SKILL.md";
    let clean_skill = ".claude/skills/clean/SKILL.md";
    let bad_agent = ".claude/agents/implicit.md";
    let clean_agent = ".claude/agents/explicit.md";
    authoring_skills(&tree, bad_skill, clean_skill);
    prompt(
        &tree,
        bad_agent,
        "implicit",
        "model: inherit\n",
        "Review files.",
    );
    prompt(
        &tree,
        clean_agent,
        "explicit",
        "tools: [Read]\nmodel: sonnet\neffort: medium\nmaxTurns: 10\n",
        "Review files.",
    );

    let cases = [
        ("WLG001", bad_skill, clean_skill),
        ("WLG002", bad_agent, clean_agent),
        ("WLG003", bad_skill, clean_skill),
        ("WLG004", bad_skill, clean_skill),
        ("WLG006", bad_skill, clean_skill),
        ("WLG007", bad_skill, clean_skill),
    ];
    let default = lint(&tree, &[], 0);
    for (rule, _, _) in cases {
        assert!(findings(&default, rule).is_empty(), "{default}");
    }
    assert!(findings(&default, "WLG005").is_empty(), "{default}");
    assert!(findings(&default, "WLC013").is_empty(), "{default}");

    let enabled = lint(&tree, AUTHORING, 0);
    check_cases(&enabled, &cases);
    check_cases(&enabled, &[("WLC013", bad_skill, clean_skill)]);
    let structure = findings(&enabled, "WLG005");
    assert_eq!(structure.len(), 1, "{enabled}");
    assert_eq!(structure[0]["severity"], "warning", "{enabled}");
    assert_eq!(
        structure[0]["path"], ".claude/skills/broken/references/orphan.md",
        "{enabled}"
    );
    assert_eq!(
        structure[0]["message"],
        "Reference `references/orphan.md` is unreferenced by the skill and its companion files",
        "{enabled}"
    );

    tree.file(
        "weaft-lint.toml",
        "version = 1\nprofiles = [\"authoring\"]\n[rules]\nWLG = \"off\"\nWLG007 = \"error\"\n",
    );
    let configured = lint(&tree, &[], 1);
    assert_eq!(findings(&configured, "WLG007")[0]["severity"], "error");
    assert!(findings(&configured, "WLG001").is_empty(), "{configured}");
}

#[test]
fn unreadable_new_layout_files_are_skipped_but_old_and_explicit_inputs_fail() {
    let tree = repo();
    let new = "plugins/inspect/agents/unreadable.md";
    let old = ".claude/agents/unreadable.md";
    plugin(&tree, "inspect", &json!({"name": "inspect"}));
    tree.file("CLAUDE.md", "Project instructions.\n");
    tree.file(new, [0xff]);
    let auto = lint(&tree, &[], 0);
    assert_eq!(
        auto["skipped"],
        json!([{"path": new, "reason": "file contents are not valid UTF-8"}]),
        "{auto}"
    );
    assert!(
        auto["files_checked"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["path"] != new),
        "{auto}"
    );
    // The directory in front of the file name is spelled per platform.
    let assert_unreadable = |report: &Value| {
        let message = report["error"]["message"].as_str().unwrap();
        assert!(message.starts_with("cannot read file "), "{report}");
        assert!(
            message.ends_with("unreadable.md: stream did not contain valid UTF-8"),
            "{report}"
        );
        assert!(report.get("findings").is_none(), "{report}");
    };
    let explicit = lint(&tree, &[new], 2);
    assert_unreadable(&explicit);

    tree.file(old, [0xff]);
    let legacy = lint(&tree, &[], 2);
    assert_unreadable(&legacy);
}

#[test]
fn emitted_plugin_checks_use_the_selected_hosts_layout() {
    let tree = repo();
    let relative = "plugins/inspect/agents/worker.md";
    tree.file("out/CLAUDE.md", "Project instructions.\n");
    tree.file(
        "out/plugins/inspect/.claude-plugin/plugin.json",
        r#"{"name":"inspect"}"#,
    );
    prompt(
        &tree,
        &format!("out/{relative}"),
        "worker",
        "permissionMode: default\n",
        "Review files.",
    );
    let claude = lint(&tree, &["--emitted", "claude-code", "out"], 0);
    assert!(
        claude["files_checked"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == relative && entry["kind"] == "claude-subagent"),
        "{claude}"
    );
    let findings = findings(&claude, "WLC010");
    assert_eq!(findings.len(), 1, "{claude}");
    assert_eq!(findings[0]["host"], "claude-code", "{claude}");
    assert_eq!(findings[0]["path"], relative, "{claude}");

    let cursor_rule = "rules/review.mdc";
    tree.file(
        &format!("out/{cursor_rule}"),
        "---\nalwaysApply: true\n---\nReview files.\n",
    );
    let cursor = lint(&tree, &["--emitted", "cursor", "out"], 0);
    let checked = cursor["files_checked"].as_array().unwrap();
    assert!(
        checked.iter().any(|entry| entry["path"] == cursor_rule),
        "{cursor}"
    );
    assert!(
        checked.iter().all(|entry| entry["path"] != relative),
        "{cursor}"
    );
    assert!(self::findings(&cursor, "WLC010").is_empty(), "{cursor}");
}

#[test]
fn newly_discovered_plugin_skills_follow_legacy_strict_escalation() {
    let tree = repo();
    let path = "plugins/inspect/skills/check/SKILL.md";
    plugin(&tree, "inspect", &json!({"name": "inspect"}));
    tree.file("CLAUDE.md", "Project instructions.\n");
    prompt(&tree, path, "check", "effort: maximal\n", "Review files.");
    for (args, status, severity) in [(&[][..], 0, "warning"), (&["--strict"][..], 1, "error")] {
        let scan = lint(&tree, args, status);
        let matches = findings(&scan, "WLS008");
        assert_eq!(matches.len(), 1, "{scan}");
        assert_eq!(matches[0]["severity"], severity, "{scan}");
        assert_eq!(matches[0]["path"], path, "{scan}");
    }

    tree.file(
        "weaft-lint.toml",
        "version = 1\n[rules]\nWLS008 = \"off\"\n",
    );
    let hidden = lint(&tree, &["--strict"], 0);
    assert!(findings(&hidden, "WLS008").is_empty(), "{hidden}");
}

#[test]
fn malformed_claude_hook_json_warns_at_its_native_path() {
    let tree = repo();
    let path = "plugins/inspect/hooks/hooks.json";
    plugin(&tree, "inspect", &json!({"name": "inspect"}));
    tree.file("CLAUDE.md", "Project instructions.\n");
    tree.file(path, r#"{"hooks": "#);
    let scan = lint(&tree, &["--strict"], 0);
    let matches = findings(&scan, "WLH001");
    assert_eq!(matches.len(), 1, "{scan}");
    assert_eq!(matches[0]["severity"], "warning", "{scan}");
    assert_eq!(matches[0]["host"], "claude-code", "{scan}");
    assert_eq!(matches[0]["path"], path, "{scan}");
}

#[test]
fn cursor_project_hooks_resolve_relative_scripts_from_the_workspace() {
    let tree = repo();
    let path = ".cursor/hooks.json";
    tree.file("weaft-lint.toml", "version = 1\nhosts = [\"cursor\"]\n");
    tree.file("scripts/valid.sh", "#!/bin/sh\nexit 0\n");
    tree.file(".cursor/scripts/wrong-base.sh", "#!/bin/sh\nexit 0\n");
    tree.file(
        path,
        r#"{"version":1,"hooks":{"stop":[{"command":"bash ./scripts/valid.sh"},{"command":"bash ./scripts/wrong-base.sh"}]}}"#,
    );
    let scan = lint(&tree, &[path], 0);
    let matches = findings(&scan, "WLH002");
    assert_eq!(matches.len(), 1, "{scan}");
    assert_eq!(matches[0]["severity"], "warning", "{scan}");
    assert_eq!(matches[0]["host"], "cursor", "{scan}");
    assert!(
        matches[0]["message"]
            .as_str()
            .unwrap()
            .contains("wrong-base.sh"),
        "{scan}"
    );
}
