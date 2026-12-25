//! Broad Bash grants and instructions that call tools the frontmatter grants or denies.

#![allow(clippy::unwrap_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;
mod pin;

use pin::{repo, scan};
use serde_json::json;

const AGENT: &str = ".claude/agents/a.md";
const SKILL: &str = ".claude/skills/a/SKILL.md";

fn broad(grant: &str) -> String {
    format!(
        "WLC014 warning claude-code .claude/settings.json: `{grant}` grants a broad Bash command scope"
    )
}

#[test]
fn settings_allow_rules_flag_unbounded_bash_and_interpreter_wildcards() {
    let tree = repo();
    let allow = [
        json!("Bash"),
        json!("Bash(*)"),
        json!("Bash( * )"),
        json!("Bash(npm *)"),
        json!("Bash(bash:*)"),
        json!("Bash(python3 -*)"),
        json!("Bash(/usr/bin/env *)"),
        json!("Bash('sh' *)"),
        json!("Bash(bash -c *)"),
        json!("Bash(node:*)"),
        json!("Bash(git status:*)"),
        json!("Bash(env FOO=1 *)"),
        json!("Bash(python3 script.py *)"),
        json!("Read(*)"),
        json!(3),
        json!("Bash(bash --norc -x *)"),
        json!("Bash(xargs -0 *)"),
        json!("Bash("),
        json!("Bash(ls)"),
    ];
    tree.file(
        ".claude/settings.json",
        json!({"permissions": {"allow": allow}}).to_string(),
    );
    let expected: Vec<String> = [
        "Bash",
        "Bash(*)",
        "Bash( * )",
        "Bash(bash:*)",
        "Bash(python3 -*)",
        "Bash(/usr/bin/env *)",
        "Bash('sh' *)",
        "Bash(bash -c *)",
        "Bash(node:*)",
        "Bash(bash --norc -x *)",
        "Bash(xargs -0 *)",
    ]
    .iter()
    .map(|grant| broad(grant))
    .collect();
    assert_eq!(scan(&tree, &[]), (0, expected));
}

#[test]
fn settings_grants_are_ignored_when_permissions_are_not_a_list() {
    for (case, settings) in [
        (
            "allow is a string",
            json!({"permissions": {"allow": "Bash"}}),
        ),
        (
            "deny holds the grant",
            json!({"permissions": {"deny": ["Bash"]}}),
        ),
        ("no permissions", json!({"model": "opus"})),
    ] {
        let tree = repo();
        tree.file(".claude/settings.json", settings.to_string());
        assert_eq!(scan(&tree, &[]), (0, Vec::<String>::new()), "{case}");
    }
}

struct Row<'a> {
    name: &'a str,
    path: &'a str,
    frontmatter: &'a str,
    body: &'a str,
    authoring: bool,
    /// `(line, message)` pairs for `WLC013`.
    expected: &'a [(usize, &'a str)],
}

fn run(rows: &[Row<'_>]) {
    for row in rows {
        let tree = repo();
        tree.file(
            row.path,
            format!(
                "---\nname: a\ndescription: Does it.\n{}---\n{}\n",
                row.frontmatter, row.body
            ),
        );
        let args: &[&str] = if row.authoring {
            &["--profile", "authoring"]
        } else {
            &[]
        };
        let expected: Vec<String> = row
            .expected
            .iter()
            .map(|(line, message)| {
                format!("WLC013 warning claude-code {}:{line}: {message}", row.path)
            })
            .collect();
        assert_eq!(scan(&tree, args), (0, expected), "{}", row.name);
    }
}

#[test]
fn denied_mcp_tools_match_by_server_prefix_only_on_a_name_boundary() {
    let excludes = "which `disallowedTools` excludes";
    let called = "Instruction calls `mcp__docs__search`";
    let message = format!("{called}, {excludes}");
    let row = |name, denied: &'static str, expected| Row {
        name,
        path: AGENT,
        frontmatter: denied,
        body: "Call mcp__docs__search.",
        authoring: false,
        expected,
    };
    run(&[
        row(
            "a whole server name",
            "disallowedTools: [mcp__docs]\n",
            &[(6, &message)],
        ),
        row(
            "a server wildcard",
            "disallowedTools: [mcp__docs__*]\n",
            &[(6, &message)],
        ),
        row(
            "the exact tool",
            "disallowedTools: [mcp__docs__search]\n",
            &[(6, &message)],
        ),
        row(
            "a bare wildcard",
            "disallowedTools: [\"*\"]\n",
            &[(6, &message)],
        ),
        row(
            "a prefix that ends mid-name",
            "disallowedTools: [mcp__doc]\n",
            &[],
        ),
        row("another server", "disallowedTools: [mcp__other]\n", &[]),
    ]);
}

#[test]
fn subagent_instructions_are_checked_against_its_literal_tools_list() {
    let not_granted = |tool: &str| {
        format!("Instruction calls `{tool}`, which the subagent's `tools` list does not grant")
    };
    let edit = not_granted("Edit");
    let search = not_granted("mcp__docs__search");
    let row = |name, tools: &'static str, body: &'static str, expected| Row {
        name,
        path: AGENT,
        frontmatter: tools,
        body,
        authoring: false,
        expected,
    };
    run(&[
        row(
            "tool missing from the list",
            "tools: [Read]\n",
            "Call the Edit tool.",
            &[(6, &edit)],
        ),
        row(
            "server wildcard grants the tool",
            "tools: [Read, \"mcp__docs__*\"]\n",
            "Call mcp__docs__search.",
            &[],
        ),
        row(
            "wildcard for another server",
            "tools: [Read, \"mcp__other__*\"]\n",
            "Call mcp__docs__search.",
            &[(6, &search)],
        ),
        row(
            "Task grants Agent",
            "tools: [Task]\n",
            "Call the Agent tool.",
            &[],
        ),
        row(
            "a bare wildcard string",
            "tools: \"*\"\n",
            "Call the Agent tool.",
            &[],
        ),
        row(
            "a list with a scoped entry is not a literal list",
            "tools: [Read, \"Bash(git *)\", \"mcp__a*b\"]\n",
            "Call the Edit tool.",
            &[],
        ),
        row(
            "a denied tool is reported once",
            "tools: [Read]\ndisallowedTools: [Edit]\n",
            "Call the Edit tool.\n\nCall the Edit tool again.",
            &[(
                7,
                "Instruction calls `Edit`, which `disallowedTools` excludes",
            )],
        ),
    ]);
}

fn skill_row<'a>(
    name: &'a str,
    authoring: bool,
    frontmatter: &'a str,
    body: &'a str,
    expected: &'a [(usize, &'a str)],
) -> Row<'a> {
    Row {
        name,
        path: SKILL,
        frontmatter,
        body,
        authoring,
        expected,
    }
}

#[test]
fn skill_instructions_need_preapproval_only_under_the_authoring_profile() {
    let ask = "Instruction calls `AskUserQuestion` without skill pre-approval in `allowed-tools`";
    let mcp = "Instruction calls `mcp__docs__search` without skill pre-approval in `allowed-tools`";
    let ask_body = "Use AskUserQuestion to confirm.";
    let mcp_body = "Call mcp__docs__search.";
    run(&[
        skill_row(
            "ask without a list, default profile",
            false,
            "",
            ask_body,
            &[],
        ),
        skill_row("ask without a list", true, "", ask_body, &[(5, ask)]),
        skill_row(
            "mcp tool outside the list",
            true,
            "allowed-tools: Read\n",
            mcp_body,
            &[(6, mcp)],
        ),
        skill_row(
            "mcp tool outside the list, default profile",
            false,
            "allowed-tools: Read\n",
            mcp_body,
            &[],
        ),
        skill_row(
            "mcp tool granted by a wildcard",
            true,
            "allowed-tools: Read, mcp__docs__*\n",
            mcp_body,
            &[],
        ),
        skill_row(
            "built-in tool needs no pre-approval",
            true,
            "allowed-tools: Read\n",
            "Use the Read tool.",
            &[],
        ),
    ]);
}

#[test]
fn a_disallowed_skill_tool_is_reported_once_on_every_profile() {
    let message = "Instruction calls `Edit`, which `disallowed-tools` excludes";
    for authoring in [false, true] {
        run(&[skill_row(
            "disallowed tool called twice",
            authoring,
            "disallowed-tools: Edit\n",
            "Call the Edit tool.\n\nCall the Edit tool again.",
            &[(6, message)],
        )]);
    }
}
