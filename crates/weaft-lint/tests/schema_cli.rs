//! Host-native frontmatter rules through the standalone linter.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;

use common::Tree;
use serde_json::Value;

const CLAUDE_AGENT: &str = ".claude/agents/example.md";
const CLAUDE_SKILL: &str = ".claude/skills/example/SKILL.md";
const CURSOR_AGENT: &str = ".cursor/agents/example.md";
const CLAUDE_SUBAGENTS: &str = "https://code.claude.com/docs/en/sub-agents";
const CURSOR_SUBAGENTS: &str = "https://docs.grok.com/build/agents-window/subagents";

/// Select hosts independently of which files the fixture contains.
fn select_hosts(tree: &Tree, hosts: &[&str]) {
    tree.file(
        "weaft-lint.toml",
        format!(
            "version = 1\nhosts = {}\n",
            serde_json::to_string(hosts).unwrap()
        ),
    );
}

/// Run against a checkout root with no fixture files yet.
fn repo() -> Tree {
    let tree = Tree::new();
    tree.git_dir(".");
    tree
}

/// Assert the exit status and return the published JSON.
fn lint(tree: &Tree, code: i32) -> Value {
    let result = tree.cmd().args(["--format", "json"]).assert().code(code);
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

/// Ensure a clean result actually checked the named files.
fn assert_clean(scan: &Value, paths: &[&str]) {
    assert_eq!(scan["findings"], serde_json::json!([]));
    let checked: Vec<_> = scan["files_checked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(checked, paths);
}

/// Find a unique rule result at the named path.
fn finding<'a>(scan: &'a Value, rule: &str, path: &str) -> &'a Value {
    let matches: Vec<_> = scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["rule"] == rule && item["path"] == path)
        .collect();
    let [item] = matches.as_slice() else {
        panic!("expected one {rule} at {path}, got {scan}");
    };
    item
}

/// Check the diagnostic details attributable to a particular reader and key.
fn assert_location(item: &Value, host: &str, severity: &str, line: u64) {
    assert_eq!(item["host"], host);
    assert_eq!(item["severity"], severity);
    assert_eq!(item["line"], line);
    assert!(item.get("column").is_none());
}

#[test]
fn native_claude_command_and_shared_skill_accept_allowed_tools() {
    let tree = repo();
    select_hosts(&tree, &["claude-code", "agents-md"]);
    let command = ".claude/commands/x.md";
    let skill = ".agents/skills/x/SKILL.md";
    tree.file(
        command,
        "---\ndescription: Reads source files\nallowed-tools: Read\n---\nRead the sources.\n",
    );
    tree.file(
        skill,
        "---\nname: x\ndescription: Reads source files\nallowed-tools: Read\n---\nRead the sources.\n",
    );
    assert_clean(&lint(&tree, 0), &[skill, command]);
}

#[test]
fn cursor_rules_can_omit_a_name_and_manual_rules_need_no_description_or_globs() {
    let tree = repo();
    select_hosts(&tree, &["cursor"]);
    let manual = ".cursor/rules/manual.mdc";
    let scoped = ".cursor/rules/scoped.mdc";
    tree.file(manual, "---\nalwaysApply: false\n---\nFollow the style.\n");
    tree.file(
        scoped,
        "---\nalwaysApply: false\nglobs: \"src/**/*.rs\"\n---\nUse rustfmt.\n",
    );
    assert_clean(&lint(&tree, 0), &[manual, scoped]);
}

#[test]
fn always_apply_makes_cursor_globs_ineffective() {
    let tree = repo();
    select_hosts(&tree, &["cursor"]);
    let path = ".cursor/rules/always.mdc";
    tree.file(
        path,
        "---\nalwaysApply: true\n'globs': \"src/**/*.rs\"\n---\nUse rustfmt.\n",
    );
    let scan = lint(&tree, 0);
    let item = finding(&scan, "WLC008", path);
    assert_location(item, "cursor", "warning", 3);
    assert!(item["message"].as_str().unwrap().contains("globs"));
}

#[test]
fn native_cursor_tools_warning_cites_the_host_source() {
    let tree = repo();
    select_hosts(&tree, &["cursor"]);
    tree.file(
        CURSOR_AGENT,
        "---\nname: example\ndescription: Reads files\ntools: [Read]\n---\nRead a file.\n",
    );
    let scan = lint(&tree, 0);
    let item = finding(&scan, "WLC008", CURSOR_AGENT);
    assert_location(item, "cursor", "warning", 4);
    assert!(item["message"].as_str().unwrap().contains("tools"));
    let details = format!("{} {}", item["message"], item["help"]);
    assert!(details.contains(CURSOR_SUBAGENTS), "{details}");
}

#[test]
fn cursor_warns_about_ignored_empty_and_null_tool_values() {
    let tree = repo();
    select_hosts(&tree, &["cursor"]);
    let empty = ".cursor/agents/empty-tools.md";
    let null = ".cursor/agents/null-tools.md";
    tree.file(empty, "---\ntools: []\n---\nRead a file.\n");
    tree.file(null, "---\ntools:\n---\nRead a file.\n");

    let scan = lint(&tree, 0);
    assert_eq!(scan["findings"].as_array().unwrap().len(), 2);
    for path in [empty, null] {
        let item = finding(&scan, "WLC008", path);
        assert_location(item, "cursor", "warning", 2);
        assert!(item["message"].as_str().unwrap().contains("tools"));
    }
}

#[test]
fn cursor_accepts_false_readonly() {
    let tree = repo();
    select_hosts(&tree, &["cursor"]);
    tree.file(CURSOR_AGENT, "---\nreadonly: false\n---\nRead a file.\n");
    assert_clean(&lint(&tree, 0), &[CURSOR_AGENT]);
}

#[test]
fn claude_subagent_warns_about_ignored_readonly() {
    let tree = repo();
    select_hosts(&tree, &["claude-code"]);
    let read_write = ".claude/agents/read-write.md";
    tree.file(
        CLAUDE_AGENT,
        "---\nname: example\ndescription: Reads files\nreadonly: true\n---\nRead a file.\n",
    );
    tree.file(
        read_write,
        "---\nname: read-write\ndescription: Reads and edits files\nreadonly: false\n---\nRead and edit a file.\n",
    );

    let scan = lint(&tree, 0);
    let item = finding(&scan, "WLC008", CLAUDE_AGENT);
    assert_location(item, "claude-code", "warning", 4);
    assert!(item["message"].as_str().unwrap().contains("readonly"));
    let details = format!("{} {}", item["message"], item["help"]);
    assert!(details.contains(CLAUDE_SUBAGENTS), "{details}");
    assert!(details.contains("supported restriction"), "{details}");
    let inert = finding(&scan, "WLC008", read_write);
    assert_location(inert, "claude-code", "warning", 4);
}

#[test]
fn claude_warns_when_a_skill_key_is_ignored() {
    let tree = repo();
    select_hosts(&tree, &["claude-code"]);
    tree.file(
        CLAUDE_SKILL,
        "---\nname: example\ndescription: Reads files\n'unknown-key': value\n---\nRead a file.\n",
    );

    let scan = lint(&tree, 0);
    let item = finding(&scan, "WLC008", CLAUDE_SKILL);
    assert_location(item, "claude-code", "warning", 4);
    assert!(item["message"].as_str().unwrap().contains("unknown-key"));
}

#[test]
fn cursor_checks_claude_agent_tools_only_when_selected() {
    let tree = repo();
    tree.file(
        CLAUDE_AGENT,
        "---\nname: example\ndescription: Reads files\ntools: [Read]\n---\nRead a file.\n",
    );
    assert_clean(&lint(&tree, 0), &[CLAUDE_AGENT]);
    select_hosts(&tree, &["claude-code"]);
    assert_clean(&lint(&tree, 0), &[CLAUDE_AGENT]);

    select_hosts(&tree, &["cursor"]);
    let scan = lint(&tree, 0);
    assert_location(
        finding(&scan, "WLC008", CLAUDE_AGENT),
        "cursor",
        "warning",
        4,
    );
}

#[test]
fn cursor_leaves_unverified_claude_agent_keys_quiet() {
    let tree = repo();
    select_hosts(&tree, &["claude-code", "cursor"]);
    tree.file(
        CLAUDE_AGENT,
        "---\nname: example\ndescription: Reads files\ndisallowedTools: Write\nbackground: true\n---\nRead a file.\n",
    );
    assert_clean(&lint(&tree, 0), &[CLAUDE_AGENT]);
}

#[test]
fn malformed_claude_subagent_frontmatter_only_gets_the_yaml_finding() {
    let tree = repo();
    select_hosts(&tree, &["claude-code", "cursor"]);
    tree.file(
        CLAUDE_AGENT,
        "---\ntools: [Read]\npermissionMode: invalid\nbad: @\n---\nRead a file.\n",
    );
    let sibling = ".claude/agents/sibling.md";
    tree.file(
        sibling,
        "---\nname: sibling\ndescription: Reads files\npermissionMode: invalid\n---\nRead a file.\n",
    );

    let scan = lint(&tree, 1);
    let item = finding(&scan, "WLS004", CLAUDE_AGENT);
    assert_eq!(item["severity"], "error");
    assert_eq!(item["line"], 4);
    assert_eq!(item["column"], 6);
    assert_eq!(
        scan["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["path"] == CLAUDE_AGENT)
            .count(),
        1
    );
    let sibling_item = finding(&scan, "WLS008", sibling);
    assert_location(sibling_item, "claude-code", "warning", 4);
}

#[test]
fn required_claude_subagent_fields_apply_only_to_a_claude_reader() {
    let tree = repo();
    let no_name = ".claude/agents/no-name.md";
    let no_description = ".claude/agents/no-description.md";
    tree.file(
        no_name,
        "---\ndescription: Reads files\n---\nRead a file.\n",
    );
    tree.file(
        no_description,
        "---\nname: no-description\n---\nRead a file.\n",
    );

    select_hosts(&tree, &["cursor"]);
    assert_clean(&lint(&tree, 0), &[no_description, no_name]);
    select_hosts(&tree, &["claude-code"]);
    let scan = lint(&tree, 1);
    for (path, key) in [(no_name, "name"), (no_description, "description")] {
        let item = finding(&scan, "WLS006", path);
        assert_eq!(item["severity"], "error");
        assert_eq!(item["host"], "claude-code");
        assert!(item["message"].as_str().unwrap().contains(key));
    }
}

#[test]
fn claude_subagent_without_frontmatter_has_missing_required_fields() {
    let tree = repo();
    tree.file(CLAUDE_AGENT, "Read a file.\n");
    let scan = lint(&tree, 1);
    let items = scan["findings"].as_array().unwrap();
    for item in items {
        assert_eq!(item["rule"], "WLS006");
        assert_eq!(item["path"], CLAUDE_AGENT);
        assert_eq!(item["severity"], "error");
        assert_eq!(item["host"], "claude-code");
        assert!(item.get("line").is_none());
        assert!(item.get("column").is_none());
    }
    for key in ["name", "description"] {
        assert!(
            items.iter().any(|item| {
                item["message"]
                    .as_str()
                    .unwrap()
                    .split(|c: char| !c.is_ascii_alphabetic())
                    .any(|word| word == key)
            }),
            "missing required-key diagnostic for {key}: {scan}"
        );
    }
}

#[test]
fn claude_subagent_warns_about_unusable_required_values() {
    let tree = repo();
    for invalid in ["\"\"", "\"   \"", "123", "true", "[entry]", "{key: value}"] {
        tree.file(
            CLAUDE_AGENT,
            format!("---\nname: {invalid}\ndescription: {invalid}\n---\nRead a file.\n"),
        );
        let scan = lint(&tree, 0);
        let items = scan["findings"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{invalid}: {scan}");
        for (item, key, line) in [(&items[0], "name", 2), (&items[1], "description", 3)] {
            assert_eq!(item["rule"], "WLS006");
            assert_eq!(item["path"], CLAUDE_AGENT);
            assert_location(item, "claude-code", "warning", line);
            assert!(item["message"].as_str().unwrap().contains(key));
            assert!(
                item["help"]
                    .as_str()
                    .unwrap()
                    .starts_with("Recommendation.")
            );
        }
    }
}

#[test]
fn claude_subagent_warns_about_present_null_required_values() {
    let tree = repo();
    tree.file(
        CLAUDE_AGENT,
        "---\nname:\ndescription: null\n---\nRead a file.\n",
    );

    let scan = lint(&tree, 0);
    let items = scan["findings"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{scan}");
    for (item, key, line) in [(&items[0], "name", 2), (&items[1], "description", 3)] {
        assert_eq!(item["rule"], "WLS006");
        assert_eq!(item["path"], CLAUDE_AGENT);
        assert_location(item, "claude-code", "warning", line);
        let message = item["message"].as_str().unwrap();
        assert!(message.contains(key) && message.contains("non-empty string"));
        assert!(
            item["help"]
                .as_str()
                .unwrap()
                .starts_with("Recommendation.")
        );
    }
}

#[test]
fn claude_subagent_name_checks_length_colons_and_leading_hyphens() {
    let tree = repo();
    for (name, valid) in [
        ("é".repeat(256), true),
        ("é".repeat(257), false),
        ("with:colon".to_owned(), false),
        ("-leading-hyphen".to_owned(), false),
        ("Working-Name".to_owned(), true),
    ] {
        tree.file(
            CLAUDE_AGENT,
            format!("---\n'name': '{name}'\ndescription: Reads files\n---\nRead a file.\n"),
        );
        let scan = lint(&tree, i32::from(!valid));
        if valid {
            assert_eq!(scan["files_checked"][0]["path"], CLAUDE_AGENT);
            assert_eq!(scan["findings"].as_array().unwrap().len(), 1, "{scan}");
            assert_location(
                finding(&scan, "WLS012", CLAUDE_AGENT),
                "claude-code",
                "warning",
                2,
            );
        } else {
            assert_location(
                finding(&scan, "WLS007", CLAUDE_AGENT),
                "claude-code",
                "error",
                2,
            );
        }
    }
}

#[test]
fn claude_skill_enums_warn_at_their_own_frontmatter_lines() {
    let tree = repo();
    tree.file(
        CLAUDE_SKILL,
        "---\ndescription: Reads files\neffort: impossible\n\"context\": inline\n---\nRead a file.\n",
    );
    let scan = lint(&tree, 0);
    let items = scan["findings"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for (item, key, line) in [(&items[0], "effort", 3), (&items[1], "context", 4)] {
        assert_eq!(item["rule"], "WLS008");
        assert_eq!(item["path"], CLAUDE_SKILL);
        assert_location(item, "claude-code", "warning", line);
        assert!(item["message"].as_str().unwrap().contains(key));
    }

    tree.file(
        CLAUDE_SKILL,
        "---\ndescription: Reads files\neffort: xhigh\ncontext: fork\n---\nRead a file.\n",
    );
    assert_clean(&lint(&tree, 0), &[CLAUDE_SKILL]);
}

#[test]
fn claude_subagent_permission_mode_and_unknown_model_are_advisory() {
    let tree = repo();
    tree.file(
        CLAUDE_AGENT,
        "---\nname: example\ndescription: Reads files\npermissionMode: invalid\nmodel: custom-deployment\n---\nRead a file.\n",
    );
    let scan = lint(&tree, 0);
    let items = scan["findings"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for (item, key, line) in [(&items[0], "permissionMode", 4), (&items[1], "model", 5)] {
        assert_eq!(item["rule"], "WLS008");
        assert_eq!(item["path"], CLAUDE_AGENT);
        assert_location(item, "claude-code", "warning", line);
        assert!(item["message"].as_str().unwrap().contains(key));
    }

    tree.file(
        CLAUDE_AGENT,
        "---\nname: example\ndescription: Reads files\npermissionMode: plan\nmodel: inherit\n---\nRead a file.\n",
    );
    assert_clean(&lint(&tree, 0), &[CLAUDE_AGENT]);
}

#[test]
fn claude_skill_and_subagent_use_their_documented_model_aliases() {
    let tree = repo();
    tree.file(
        CLAUDE_AGENT,
        "---\nname: example\ndescription: Reads files\nmodel: opusplan[1m]\n---\nRead a file.\n",
    );
    tree.file(
        CLAUDE_SKILL,
        "---\ndescription: Reads files\nmodel: opusplan[1m]\n---\nRead a file.\n",
    );
    let scan = lint(&tree, 0);
    assert_eq!(scan["findings"].as_array().unwrap().len(), 1);
    let item = finding(&scan, "WLS008", CLAUDE_AGENT);
    assert_location(item, "claude-code", "warning", 4);
    assert!(item["help"].as_str().unwrap().contains(CLAUDE_SUBAGENTS));
}

#[test]
fn claude_skill_listing_cap_counts_both_fields_in_characters() {
    let tree = repo();
    let description = "é".repeat(768);
    for when_len in [768, 769] {
        let when = "é".repeat(when_len);
        tree.file(
            CLAUDE_SKILL,
            format!("---\nname: example\n'description': '{description}'\nwhen_to_use: '{when}'\n---\nRead a file.\n"),
        );
        let scan = lint(&tree, 0);
        if when_len == 768 {
            assert_clean(&scan, &[CLAUDE_SKILL]);
        } else {
            let item = finding(&scan, "WLS009", CLAUDE_SKILL);
            assert_eq!(item["host"], "claude-code");
            assert_eq!(item["severity"], "warning");
            assert!(matches!(item["line"].as_u64(), Some(3 | 4)));
            assert!(item.get("column").is_none());
            assert!(
                format!("{} {}", item["message"], item["help"])
                    .to_ascii_lowercase()
                    .contains("listing")
            );
        }
    }
}
