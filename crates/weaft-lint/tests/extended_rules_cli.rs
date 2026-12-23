//! Extended rule behavior through discovery and the public JSON v1 output.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;

use common::Tree;
use serde_json::{Value, json};

const AUTHORING: &[&str] = &["--profile", "authoring"];
const MARKET: &str = ".claude-plugin/marketplace.json";
const SETTINGS: &str = ".claude/settings.json";

fn repo() -> Tree {
    let tree = Tree::new();
    tree.git_dir(".");
    tree
}

fn lint(tree: &Tree, args: &[&str], code: i32) -> Value {
    let result = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .code(code);
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

fn findings<'a>(scan: &'a Value, rule: &str) -> Vec<&'a Value> {
    scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["rule"] == rule)
        .collect()
}

fn check_cases(scan: &Value, cases: &[(&str, &str, &str)]) {
    let mut problems = Vec::new();
    for (rule, bad, good) in cases {
        let matches = findings(scan, rule);
        if !matches
            .iter()
            .any(|item| item["path"] == *bad && item["severity"] == "warning")
        {
            problems.push(format!("missing {rule} warning at {bad}"));
        }
        if matches.iter().any(|item| item["path"] == *good) {
            problems.push(format!("unexpected {rule} at {good}"));
        }
    }
    assert!(problems.is_empty(), "{}\n{scan}", problems.join("\n"));
}

fn prompt(tree: &Tree, path: &str, name: &str, fields: &str, body: &str) {
    tree.file(
        path,
        format!("---\nname: {name}\ndescription: Reviews files.\n{fields}---\n{body}\n"),
    );
}

fn plugin(tree: &Tree, dir: &str, contents: &Value) {
    tree.file(
        &format!("plugins/{dir}/.claude-plugin/plugin.json"),
        contents.to_string(),
    );
}

fn marketplace(tree: &Tree, entries: &Value) {
    tree.file(
        MARKET,
        json!({"name": "test-market", "owner": {"name": "Fixture"}, "plugins": entries})
            .to_string(),
    );
}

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

fn assert_native_and_emitted_references(body: &str, expected: &[&str]) {
    let path = "plugins/inspect/skills/check/SKILL.md";
    for (prefix, args) in [
        ("", &[][..]),
        ("out/", &["--emitted", "claude-code", "out"][..]),
    ] {
        let tree = repo();
        tree.file(
            &format!("{prefix}plugins/inspect/.claude-plugin/plugin.json"),
            r#"{"name":"inspect"}"#,
        );
        tree.file(
            &format!("{prefix}plugins/inspect/shared/worker.md"),
            "# Worker\n",
        );
        tree.file(
            &format!("{prefix}plugins/inspect/shared/notes(v2).md"),
            "# Notes\n",
        );
        tree.file(
            &format!("{prefix}plugins/inspect/working file.md"),
            "Present.",
        );
        tree.file(
            &format!("{prefix}plugins/inspect/v1.2/present.txt"),
            "Present.",
        );
        prompt(&tree, &format!("{prefix}{path}"), "check", "", body);

        let scan = lint(&tree, args, 0);
        assert!(
            scan["files_checked"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["path"] == path),
            "fixture was not checked for {args:?}\n{scan}"
        );
        let actual = findings(&scan, "WLX006");
        for &message in expected {
            assert!(
                actual.iter().any(|item| {
                    item["message"] == message
                        && item["path"] == path
                        && item["severity"] == "warning"
                        && item["host"] == "claude-code"
                }),
                "missing diagnostic {message} for {args:?}\n{scan}"
            );
        }
        assert_eq!(
            actual.len(),
            expected.len(),
            "unexpected diagnostics for {args:?}\n{scan}"
        );
    }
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

fn hooks(tree: &Tree, groups: &Value) {
    tree.file(
        SETTINGS,
        json!({"hooks": {"PreToolUse": groups}}).to_string(),
    );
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
    let missing: Vec<_> = ["WLH001", "WLH002", "WLH003", "WLH004"]
        .into_iter()
        .filter(|rule| {
            !findings(&scan, rule)
                .iter()
                .any(|item| item["severity"] == "warning" && item["host"] == "claude-code")
        })
        .collect();
    assert!(
        missing.is_empty(),
        "missing hook warnings {missing:?}\n{scan}"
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
    for rule in ["WLH001", "WLH002", "WLH003", "WLH004"] {
        assert!(findings(&clean, rule).is_empty(), "{clean}");
    }
}

fn authoring_skills(tree: &Tree, bad_skill: &str, clean_skill: &str) {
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
    assert!(
        structure[0]["path"] == ".claude/skills/broken/references/orphan.md"
            || structure[0]["path"] == bad_skill,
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
    assert!(
        auto["skipped"].as_array().unwrap().iter().any(|entry| {
            entry["path"] == new
                && entry["reason"]
                    .as_str()
                    .is_some_and(|reason| !reason.is_empty())
        }),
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
    let explicit = lint(&tree, &[new], 2);
    assert!(explicit["error"].is_object(), "{explicit}");

    tree.file(old, [0xff]);
    let legacy = lint(&tree, &[], 2);
    assert!(legacy["error"].is_object(), "{legacy}");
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
