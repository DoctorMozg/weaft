use super::*;

#[test]
fn agent_fields_follow_host_scope() {
    let tree = repo();
    let plugin_agent = "plugins/review/agents/worker.md";
    let project_agent = ".claude/agents/worker.md";
    let obsolete = ".opencode/agents/obsolete.md";
    let current = ".opencode/agent/current.md";
    plugin(&tree, "review", &json!({"name": "review"}));
    for path in [plugin_agent, project_agent] {
        prompt(
            &tree,
            path,
            "worker",
            "hooks: {}\npermissionMode: default\n",
            "Review the files.",
        );
    }
    prompt(
        &tree,
        obsolete,
        "obsolete",
        "tools:\n  read: true\nmaxSteps: 4\n",
        "Review the files.",
    );
    prompt(
        &tree,
        current,
        "current",
        "permission:\n  read: allow\n",
        "Review the files.",
    );

    let scan = lint(&tree, &["--strict"], 0);
    check_cases(
        &scan,
        &[
            ("WLC010", plugin_agent, project_agent),
            ("WLC011", obsolete, current),
        ],
    );
    assert!(
        findings(&scan, "WLS011")
            .iter()
            .all(|item| item["path"] != obsolete),
        "legacy OpenCode field types are valid even when deprecated: {scan}"
    );
}

#[test]
fn claude_agent_checks_effective_tool_lists_and_field_values() {
    let tree = repo();
    let restrictive = ".claude/agents/restrictive.md";
    let broad = ".claude/agents/broad.md";
    let clean = ".claude/agents/clean.md";
    prompt(
        &tree,
        restrictive,
        "restrictive",
        "tools: [Read, Grepp]\n",
        "Use the `Edit` tool to update the report.",
    );
    prompt(
        &tree,
        broad,
        "different-name",
        "tools: [Read, Bash]\nbackground: \"true\"\n",
        "Review the files.",
    );
    prompt(
        &tree,
        clean,
        "clean",
        "tools: Read, Grep, Edit, mcp__docs__search, Bash(git status:*)\ndisallowedTools: Bash\nbackground: false\nmaxTurns: 0\n",
        "Use the `Edit` tool to update the report.\n\n```text\nUse the Write tool.\n```",
    );

    let scan = lint(&tree, &["--strict"], 0);
    check_cases(
        &scan,
        &[
            ("WLC012", restrictive, clean),
            ("WLC013", restrictive, clean),
            ("WLC014", broad, clean),
            ("WLS011", broad, clean),
            ("WLS012", broad, clean),
        ],
    );
}

#[test]
fn duplicate_yaml_keeps_legacy_errors_and_has_a_location_on_new_paths() {
    let tree = repo();
    let legacy = ".claude/skills/legacy/SKILL.md";
    let duplicate = "plugins/inspect/skills/duplicate/SKILL.md";
    let clean = "plugins/inspect/skills/clean/SKILL.md";
    plugin(&tree, "inspect", &json!({"name": "inspect"}));
    let metadata = "metadata:\n  \"author\": First\n  author: Second\n";
    for (path, name) in [(legacy, "legacy"), (duplicate, "duplicate")] {
        prompt(&tree, path, name, metadata, "Review files.");
    }
    prompt(
        &tree,
        clean,
        "clean",
        "metadata:\n  author: First\n  notes: |\n    author: inside text\n",
        "Review files.",
    );

    let portable = lint(&tree, &["--profile", "portable", legacy], 1);
    for (rule, level) in [("WLS004", "warning"), ("WLA007", "error")] {
        let matches = findings(&portable, rule);
        assert_eq!(matches.len(), 1, "{portable}");
        assert_eq!(matches[0]["severity"], level, "{portable}");
    }
    assert!(findings(&portable, "WLS010").is_empty(), "{portable}");

    let scan = lint(&tree, &[], 0);
    check_cases(&scan, &[("WLS010", duplicate, clean)]);
    assert!(
        findings(&scan, "WLS010")
            .iter()
            .all(|item| item["path"] != legacy)
    );
    let new_portable = lint(&tree, &["--profile", "portable", "plugins/inspect"], 0);
    assert_eq!(findings(&new_portable, "WLS010").len(), 1, "{new_portable}");
    for rule in ["WLS004", "WLA007"] {
        assert!(findings(&new_portable, rule).is_empty(), "{new_portable}");
    }
    let duplicates = findings(&scan, "WLS010");
    assert_eq!(duplicates[0]["line"], 6);
    assert!(
        duplicates[0]["message"]
            .as_str()
            .unwrap()
            .contains("author"),
        "{scan}"
    );
}

#[test]
fn a_new_layout_keeps_legacy_parse_handling_when_passed_as_an_explicit_file() {
    let tree = repo();
    let path = ".opencode/agents/dup.md";
    prompt(
        &tree,
        path,
        "dup",
        "description: Repeated.\n",
        "Review files.",
    );
    for hosts in ["", "hosts = [\"claude-code\"]\n"] {
        tree.file(
            "weaft-lint.toml",
            format!("version = 1\n{hosts}[rules]\nWLM001 = \"error\"\n"),
        );
        let scan = lint(&tree, &[path], 1);
        assert_eq!(scan["files_checked"][0]["kind"], "prompt");
        assert_eq!(findings(&scan, "WLM001")[0]["severity"], "error", "{scan}");
        assert!(findings(&scan, "WLS010").is_empty(), "{scan}");
    }
}

#[test]
fn markdown_rules_respect_fence_delimiters_and_resolve_local_links() {
    let tree = repo();
    let bad = ".claude/skills/broken/SKILL.md";
    let clean = ".claude/skills/clean/SKILL.md";
    let explicit = "team-prompt.md";
    let explicit_clean = "clean-prompt.md";
    prompt(
        &tree,
        bad,
        "broken",
        "",
        "[Missing notes](./references/missing.md)\n\n````text\n```\nstill in the fence",
    );
    prompt(
        &tree,
        clean,
        "clean",
        "",
        "[Local notes](./references/notes.md)\n\n[Reference](https://example.com/manual)\n\n[Section](#notes)\n\n````text\n```\n[Illustration](./references/example.md)\n~~~~\n````",
    );
    tree.file(".claude/skills/clean/references/notes.md", "# Notes\n");
    tree.file(explicit, "~~~text\nA custom prompt\n");
    tree.file(explicit_clean, "~~~text\nA complete prompt\n~~~\n");

    let scan = lint(&tree, &[], 0);
    check_cases(&scan, &[("WLS014", bad, clean), ("WLX006", bad, clean)]);
    let explicit_scan = lint(&tree, &[explicit, explicit_clean], 0);
    check_cases(&explicit_scan, &[("WLS014", explicit, explicit_clean)]);
}

#[test]
fn root_marker_path_elisions_do_not_warn() {
    assert_native_and_emitted_references("Use `<PLUGIN_ROOT>/...` or `<SKILL_DIR>/...`.", &[]);
}

#[test]
fn paths_with_nested_elision_segments_do_not_warn() {
    assert_native_and_emitted_references(
        concat!(
            "See `<PLUGIN_ROOT>/shared/.../worker.md` or the [example](<SKILL_DIR>/references/.../notes.md).\n",
            "Browse <PLUGIN_ROOT>/unshipped/...\n",
            "Browse <PLUGIN_ROOT>/unshipped/README.md\n",
            "Browse `<SKILL_DIR>/unshipped/...`.\n",
            "Read `<PLUGIN_ROOT>/shared/missing.md`.\n",
            "Read the [missing notes](<SKILL_DIR>/references/missing.md).\n",
            "Browse `<PLUGIN_ROOT>/unshipped/...`!\n",
            "Where is `<PLUGIN_ROOT>/unshipped/...`?\n",
            "Browse `<SKILL_DIR>/references/...`!\n",
            "Where is `<SKILL_DIR>/references/...`?\n",
            "Browse `<PLUGIN_ROOT>/...`!\n",
            "Where is `<PLUGIN_ROOT>/...`?\n",
            "Browse `<SKILL_DIR>/...`!\n",
            "Where is `<SKILL_DIR>/...`?"
        ),
        &[
            "Local artifact reference `<PLUGIN_ROOT>/unshipped/README.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/shared/missing.md` does not exist",
            "Local artifact reference `<SKILL_DIR>/references/missing.md` does not exist",
        ],
    );
}

#[test]
fn closing_punctuation_after_a_path_is_not_part_of_it() {
    assert_native_and_emitted_references(
        concat!(
            "Shared rules (see `<PLUGIN_ROOT>/shared/worker.md`).\n",
            "Shared rules (see <PLUGIN_ROOT>/shared/worker.md).\n",
            "Shared rules [see `<PLUGIN_ROOT>/shared/worker.md`]!\n",
            "Versioned notes (<PLUGIN_ROOT>/shared/notes(v2).md).\n",
            "Gone (see `<PLUGIN_ROOT>/shared/missing.md`)."
        ),
        &["Local artifact reference `<PLUGIN_ROOT>/shared/missing.md` does not exist"],
    );
}

#[test]
fn structured_path_elisions_are_not_rechecked_as_bare_paths() {
    assert_native_and_emitted_references(
        concat!(
            "See (for example `<PLUGIN_ROOT>/parenthesized/...`) and <SKILL_DIR>/references/bare-missing.md;\n",
            "Read \"`<SKILL_DIR>/quoted/...`\"?\n",
            "Read `<SKILL_DIR>/with spaces/.../notes.md`.\n",
            "Read the [example](<./references/with spaces/.../notes.md>).\n",
            "Read the [example]( <PLUGIN_ROOT>/linked/...).\n",
            "Read `<PLUGIN_ROOT>/shared/worker.md`.\n",
            "Read the [missing notes](<SKILL_DIR>/references/missing.md).\n",
            "Read `<PLUGIN_ROOT>/../outside.md`.\n",
            "Run `cat <PLUGIN_ROOT>/unshipped/...`!\n",
            "Run `cat <PLUGIN_ROOT>/shared/missing-command.md`\n",
            "Open <PLUGIN_ROOT>/query.md?sample=/...\n",
            "Open <PLUGIN_ROOT>/%2E%2E/anchor.md#sample=/..."
        ),
        &[
            "Local artifact reference `<SKILL_DIR>/references/bare-missing.md` does not exist",
            "Local artifact reference `<SKILL_DIR>/with` does not exist",
            "Local artifact reference `<SKILL_DIR>/with spaces/.../notes.md` does not exist",
            "Local artifact reference `<SKILL_DIR>/references/missing.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/../outside.md` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/shared/missing-command.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/query.md?sample=/` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/%2E%2E/anchor.md#sample=/` escapes its known root",
        ],
    );
}

#[test]
fn elisions_in_a_code_span_preserve_neighboring_concrete_references() {
    assert_native_and_emitted_references(
        concat!(
            "Compare `<SKILL_DIR>/with spaces/... <SKILL_DIR>/references/after-elision.md`\n",
            "Compare `<SKILL_DIR>/examples/.../worker.md <SKILL_DIR>/../after-elision.md`\n",
            "Compare `<SKILL_DIR>/references/before-elision.md <SKILL_DIR>/other spaces/.../worker.md`\n",
            "Compare `<PLUGIN_ROOT>/../before-elision.md <SKILL_DIR>/examples/.../worker.md`\n",
            "Compare `<PLUGIN_ROOT>/parent-before.md (<SKILL_DIR>/references/.../notes.md)`.\n",
            "Compare `<PLUGIN_ROOT>/../parent-before.md (<SKILL_DIR>/references/.../notes.md)`."
        ),
        &[
            "Local artifact reference `<SKILL_DIR>/with` does not exist",
            "Local artifact reference `<SKILL_DIR>/other` does not exist",
            "Local artifact reference `<SKILL_DIR>/references/after-elision.md` does not exist",
            "Local artifact reference `<SKILL_DIR>/../after-elision.md` escapes its known root",
            "Local artifact reference `<SKILL_DIR>/references/before-elision.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/../before-elision.md` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/parent-before.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/../parent-before.md` escapes its known root",
        ],
    );
}

#[test]
fn quoted_elisions_do_not_create_truncated_path_warnings() {
    assert_native_and_emitted_references(
        concat!(
            "Open (`\"<SKILL_DIR>/with spaces/.../notes.md\"`).\n",
            "Open (`'<PLUGIN_ROOT>/separate spaces/.../notes.md'`).\n",
            "Run `cat \"<SKILL_DIR>/command spaces/.../notes.md\" <PLUGIN_ROOT>/../quoted-neighbor.md`.\n",
            "Open (`\"<PLUGIN_ROOT>/working file.md\" \"<SKILL_DIR>/terminal spaces/...\"`).\n",
            "Open (`\"<PLUGIN_ROOT>/missing file.md\" \"<SKILL_DIR>/terminal spaces/...\"`).\n",
            "Run `cat \"<PLUGIN_ROOT>/working file.md\"; cat \"<SKILL_DIR>/terminal spaces/...\"`."
        ),
        &[
            "Local artifact reference `<PLUGIN_ROOT>/../quoted-neighbor.md` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/missing file.md` does not exist",
        ],
    );
}

#[test]
fn ambiguous_quoted_elisions_keep_separate_rooted_warnings() {
    assert_native_and_emitted_references(
        concat!(
            "Compare `\"<SKILL_DIR>/examples/.../notes.md or <SKILL_DIR>/missing.md\"`\n",
            "Compare `'<SKILL_DIR>/examples/.../notes.md or <SKILL_DIR>/../outside.md'`\n",
            "Compare `\"<SKILL_DIR>/examples/.../notes.md#details or <PLUGIN_ROOT>/other-missing.md\"`\n",
            "Compare `'<SKILL_DIR>/examples/.../notes.md?view=short or <PLUGIN_ROOT>/../other-outside.md'`"
        ),
        &[
            "Local artifact reference `<SKILL_DIR>/missing.md` does not exist",
            "Local artifact reference `<SKILL_DIR>/../outside.md` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/other-missing.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/../other-outside.md` escapes its known root",
        ],
    );
}

#[test]
fn adjacent_text_keeps_quoted_fragments_eligible_for_path_warnings() {
    assert_native_and_emitted_references(
        concat!(
            "Run `cat \"<PLUGIN_ROOT>/../outside folder/...\"backup`.\n",
            "Run `cat \"<PLUGIN_ROOT>/../quiet folder/...\"`."
        ),
        &["Local artifact reference `<PLUGIN_ROOT>/../outside` escapes its known root"],
    );
}

#[test]
fn escaped_quotes_leave_concrete_path_warnings_eligible() {
    assert_native_and_emitted_references(
        concat!(
            r#"Run `cat "<PLUGIN_ROOT>/../outside folder/...\" backup"`."#,
            "\n",
            r#"Run `cat "<PLUGIN_ROOT>/../quiet folder/..."`."#,
        ),
        &["Local artifact reference `<PLUGIN_ROOT>/../outside` escapes its known root"],
    );
}

#[test]
fn quoted_path_fallback_keeps_concrete_escape_warnings() {
    assert_native_and_emitted_references(
        concat!(
            r#"Run `show "<PLUGIN_ROOT>/shared/worker.md extra/../../../outside.md?tag=\draft" "<SKILL_DIR>/examples/.../notes.md"`."#,
            "\n",
            r#"Run `show "<PLUGIN_ROOT>/../Research & Development.md" "<SKILL_DIR>/quiet folder/..."`."#,
            "\n",
            r#"Run `show "<PLUGIN_ROOT>/../Quarterly 100% Margin.txt" "<SKILL_DIR>/quiet folder/..."`."#,
            "\n",
            r#"Run `show "<PLUGIN_ROOT>/shared/worker.md variant/../../../second-outside.md?view=short or <SKILL_DIR>/suffix-missing.md" "<SKILL_DIR>/quiet folder/..."`."#,
        ),
        &[
            r"Local artifact reference `<PLUGIN_ROOT>/shared/worker.md extra/../../../outside.md?tag=\draft` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/../Research` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/../Quarterly` escapes its known root",
            "Local artifact reference `<PLUGIN_ROOT>/shared/worker.md variant/../../../second-outside.md?view=short or <SKILL_DIR>/suffix-missing.md` escapes its known root",
            "Local artifact reference `<SKILL_DIR>/suffix-missing.md` does not exist",
        ],
    );
}

#[test]
fn command_arguments_with_relative_elisions_preserve_root_escape_warnings() {
    assert_native_and_emitted_references(
        concat!(
            "Run `cat <PLUGIN_ROOT>/../outside.md ./references/.../example.md`.\n",
            "Run `cat ${CLAUDE_PLUGIN_ROOT}/../outside.md ../references/.../example.md`.\n",
            "Run `cat <SKILL_DIR>/missing-command.md examples/.../notes.md`.\n",
            "Run `cat <PLUGIN_ROOT>/shared/worker.md; cat examples/.../notes.md`.\n",
            "Run `cat <PLUGIN_ROOT>/punctuated-missing.md; cat examples/.../notes.md`."
        ),
        &[
            "Local artifact reference `<PLUGIN_ROOT>/../outside.md` escapes its known root",
            "Local artifact reference `${CLAUDE_PLUGIN_ROOT}/../outside.md` escapes its known root",
            "Local artifact reference `<SKILL_DIR>/missing-command.md` does not exist",
            "Local artifact reference `<PLUGIN_ROOT>/punctuated-missing.md` does not exist",
        ],
    );
}
