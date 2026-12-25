//! Complete output order when several rule families fire on several files.

#![allow(clippy::unwrap_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;
#[expect(dead_code, reason = "this suite does not use the listing helpers")]
mod pin;

use common::Tree;
use pin::repo;
use serde_json::{Value, json};

const TEXT: &str = concat!(
    "warning[WLS012 agent-name-filename-mismatch]: Agent name `other` differs from filename stem `review`\n",
    "  --> .claude/agents/review.md:2\n",
    "warning[WLS012 agent-name-filename-mismatch]: Agent name `other` differs from filename stem `review`\n",
    "  --> .claude/agents/review.md:2\n",
    "warning[WLC008 key-ignored-by-host]: `cursor` does not document support for `tools`\n",
    "  --> .claude/agents/review.md:4\n",
    "  help: Recommendation. Verify which settings this host uses to restrict tools. Source: https://docs.grok.com/build/agents-window/subagents#configuration-fields (checked 2026-12-10).\n",
    "warning[WLC014 unscoped-bash-grant]: `Bash` grants a broad Bash command scope\n",
    "  --> .claude/agents/review.md:4\n",
    "  help: Grant the intended command and its argument boundary. An interpreter wildcard can execute arbitrary commands.\n",
    "warning[WLC013 ungranted-tool-reference]: Instruction calls `Edit`, which the subagent's `tools` list does not grant\n",
    "  --> .claude/agents/review.md:6\n",
    "warning[WLC014 unscoped-bash-grant]: `Bash` grants a broad Bash command scope\n",
    "  --> .claude/settings.json\n",
    "  help: Grant the intended command and its argument boundary. An interpreter wildcard can execute arbitrary commands.\n",
    "warning[WLC014 unscoped-bash-grant]: `Bash(bash:*)` grants a broad Bash command scope\n",
    "  --> .claude/settings.json\n",
    "  help: Grant the intended command and its argument boundary. An interpreter wildcard can execute arbitrary commands.\n",
    "warning[WLH001 hook-schema-invalid]: Bogus: unrecognized hook event for this host\n",
    "  --> .claude/settings.json\n",
    "warning[WLH001 hook-schema-invalid]: PreToolUse[0]: malformed matcher `[`\n",
    "  --> .claude/settings.json\n",
    "warning[WLH002 hook-script-missing-or-not-exec]: SessionStart[0].hooks[0]: hook script `.claude/hooks/missing.sh` is missing\n",
    "  --> .claude/settings.json\n",
    "warning[WLH003 hook-computed-or-inline-command]: SessionStart[0].hooks[0]: shell command expands an unquoted hook root\n",
    "  --> .claude/settings.json\n",
    "warning[WLS004 yaml-parse]: Invalid YAML frontmatter: metadata: duplicate entry with key \"a\" at line 5 column 3\n",
    "  --> .claude/skills/s/SKILL.md:5:3\n",
    "  help: Recommendation. Fix the YAML frontmatter. Claude Code loads this file in a degraded state.\n",
    "warning[WLH001 hook-schema-invalid]: Hook configuration: expected a positive integer in `version`\n",
    "  --> .cursor/hooks.json\n",
    "warning[WLH001 hook-schema-invalid]: stop[0]: unrecognized handler type `agent`\n",
    "  --> .cursor/hooks.json\n",
    "warning[WLP016 undeclared-plugin-dependency]: Dispatch to `review:check` requires a dependency on plugin `audit`\n",
    "  --> plugins/caller/agents/dispatch.md:4\n",
    "warning[WLH001 hook-schema-invalid]: Bogus: unrecognized hook event for this host\n",
    "  --> plugins/shared/hooks/hooks.json\n",
    "warning[WLH001 hook-schema-invalid]: stop: unrecognized hook event for this host\n",
    "  --> plugins/shared/hooks/hooks.json\n",
    "warning[WLH001 hook-schema-invalid]: Bogus: unrecognized hook event for this host\n",
    "  --> plugins/shared/hooks/hooks.json\n",
    "warning[WLH001 hook-schema-invalid]: stop[0]: expected `timeout` to be a number\n",
    "  --> plugins/shared/hooks/hooks.json\n",
    "0 errors, 19 warnings in 13 files\n",
);

const EXPECTED_JSON: &str = r#"{
    "version": 1,
    "findings": [
        {
            "rule": "WLS012",
            "name": "agent-name-filename-mismatch",
            "severity": "warning",
            "path": ".claude/agents/review.md",
            "line": 2,
            "message": "Agent name `other` differs from filename stem `review`",
            "host": "claude-code"
        },
        {
            "rule": "WLS012",
            "name": "agent-name-filename-mismatch",
            "severity": "warning",
            "path": ".claude/agents/review.md",
            "line": 2,
            "message": "Agent name `other` differs from filename stem `review`",
            "host": "cursor"
        },
        {
            "rule": "WLC008",
            "name": "key-ignored-by-host",
            "severity": "warning",
            "path": ".claude/agents/review.md",
            "line": 4,
            "message": "`cursor` does not document support for `tools`",
            "help": "Recommendation. Verify which settings this host uses to restrict tools. Source: https://docs.grok.com/build/agents-window/subagents#configuration-fields (checked 2026-12-10).",
            "host": "cursor"
        },
        {
            "rule": "WLC014",
            "name": "unscoped-bash-grant",
            "severity": "warning",
            "path": ".claude/agents/review.md",
            "line": 4,
            "message": "`Bash` grants a broad Bash command scope",
            "help": "Grant the intended command and its argument boundary. An interpreter wildcard can execute arbitrary commands.",
            "host": "claude-code"
        },
        {
            "rule": "WLC013",
            "name": "ungranted-tool-reference",
            "severity": "warning",
            "path": ".claude/agents/review.md",
            "line": 6,
            "message": "Instruction calls `Edit`, which the subagent's `tools` list does not grant",
            "host": "claude-code"
        },
        {
            "rule": "WLC014",
            "name": "unscoped-bash-grant",
            "severity": "warning",
            "path": ".claude/settings.json",
            "message": "`Bash` grants a broad Bash command scope",
            "help": "Grant the intended command and its argument boundary. An interpreter wildcard can execute arbitrary commands.",
            "host": "claude-code"
        },
        {
            "rule": "WLC014",
            "name": "unscoped-bash-grant",
            "severity": "warning",
            "path": ".claude/settings.json",
            "message": "`Bash(bash:*)` grants a broad Bash command scope",
            "help": "Grant the intended command and its argument boundary. An interpreter wildcard can execute arbitrary commands.",
            "host": "claude-code"
        },
        {
            "rule": "WLH001",
            "name": "hook-schema-invalid",
            "severity": "warning",
            "path": ".claude/settings.json",
            "message": "Bogus: unrecognized hook event for this host",
            "host": "claude-code"
        },
        {
            "rule": "WLH001",
            "name": "hook-schema-invalid",
            "severity": "warning",
            "path": ".claude/settings.json",
            "message": "PreToolUse[0]: malformed matcher `[`",
            "host": "claude-code"
        },
        {
            "rule": "WLH002",
            "name": "hook-script-missing-or-not-exec",
            "severity": "warning",
            "path": ".claude/settings.json",
            "message": "SessionStart[0].hooks[0]: hook script `.claude/hooks/missing.sh` is missing",
            "host": "claude-code"
        },
        {
            "rule": "WLH003",
            "name": "hook-computed-or-inline-command",
            "severity": "warning",
            "path": ".claude/settings.json",
            "message": "SessionStart[0].hooks[0]: shell command expands an unquoted hook root",
            "host": "claude-code"
        },
        {
            "rule": "WLS004",
            "name": "yaml-parse",
            "severity": "warning",
            "path": ".claude/skills/s/SKILL.md",
            "line": 5,
            "column": 3,
            "message": "Invalid YAML frontmatter: metadata: duplicate entry with key \"a\" at line 5 column 3",
            "help": "Recommendation. Fix the YAML frontmatter. Claude Code loads this file in a degraded state.",
            "host": "claude-code"
        },
        {
            "rule": "WLH001",
            "name": "hook-schema-invalid",
            "severity": "warning",
            "path": ".cursor/hooks.json",
            "message": "Hook configuration: expected a positive integer in `version`",
            "host": "cursor"
        },
        {
            "rule": "WLH001",
            "name": "hook-schema-invalid",
            "severity": "warning",
            "path": ".cursor/hooks.json",
            "message": "stop[0]: unrecognized handler type `agent`",
            "host": "cursor"
        },
        {
            "rule": "WLP016",
            "name": "undeclared-plugin-dependency",
            "severity": "warning",
            "path": "plugins/caller/agents/dispatch.md",
            "line": 4,
            "message": "Dispatch to `review:check` requires a dependency on plugin `audit`",
            "host": "claude-code"
        },
        {
            "rule": "WLH001",
            "name": "hook-schema-invalid",
            "severity": "warning",
            "path": "plugins/shared/hooks/hooks.json",
            "message": "Bogus: unrecognized hook event for this host",
            "host": "claude-code"
        },
        {
            "rule": "WLH001",
            "name": "hook-schema-invalid",
            "severity": "warning",
            "path": "plugins/shared/hooks/hooks.json",
            "message": "stop: unrecognized hook event for this host",
            "host": "claude-code"
        },
        {
            "rule": "WLH001",
            "name": "hook-schema-invalid",
            "severity": "warning",
            "path": "plugins/shared/hooks/hooks.json",
            "message": "Bogus: unrecognized hook event for this host",
            "host": "cursor"
        },
        {
            "rule": "WLH001",
            "name": "hook-schema-invalid",
            "severity": "warning",
            "path": "plugins/shared/hooks/hooks.json",
            "message": "stop[0]: expected `timeout` to be a number",
            "host": "cursor"
        }
    ],
    "files_checked": [
        {
            "path": ".claude-plugin/marketplace.json",
            "kind": "marketplace-manifest"
        },
        {
            "path": ".claude/agents/review.md",
            "kind": "claude-subagent"
        },
        {
            "path": ".claude/settings.json",
            "kind": "host-settings"
        },
        {
            "path": ".claude/skills/s/SKILL.md",
            "kind": "claude-skill"
        },
        {
            "path": ".cursor/hooks.json",
            "kind": "hook-config"
        },
        {
            "path": "AGENTS.md",
            "kind": "agents-md"
        },
        {
            "path": "plugins/audit/.claude-plugin/plugin.json",
            "kind": "plugin-manifest"
        },
        {
            "path": "plugins/audit/agents/check.md",
            "kind": "claude-subagent"
        },
        {
            "path": "plugins/caller/.claude-plugin/plugin.json",
            "kind": "plugin-manifest"
        },
        {
            "path": "plugins/caller/agents/dispatch.md",
            "kind": "claude-subagent"
        },
        {
            "path": "plugins/shared/.claude-plugin/plugin.json",
            "kind": "plugin-manifest"
        },
        {
            "path": "plugins/shared/.cursor-plugin/plugin.json",
            "kind": "plugin-manifest"
        },
        {
            "path": "plugins/shared/hooks/hooks.json",
            "kind": "hook-config"
        }
    ],
    "skipped": [],
    "summary": {
        "errors": 0,
        "warnings": 19
    }
}"#;

/// Findings land on shared paths, equal lines and shared rule codes, so ties are visible.
fn mixed_tree() -> Tree {
    let tree = repo();
    tree.file(
        ".claude/settings.json",
        json!({
            "permissions": {"allow": ["Bash", "Bash(bash:*)"]},
            "hooks": {
                "Bogus": [],
                "SessionStart": [{"hooks": [
                    {"type": "command", "command": "${CLAUDE_PROJECT_DIR}/.claude/hooks/missing.sh", "shell": "bash"}
                ]}],
                "PreToolUse": [{"matcher": "[", "hooks": []}]
            }
        })
        .to_string(),
    );
    tree.file(
        ".claude/agents/review.md",
        "---\nname: other\ndescription: Reviews files.\ntools: [Read, Bash]\n---\nCall the Edit tool.\n",
    );
    tree.file(
        ".claude/skills/s/SKILL.md",
        "---\nname: s\ndescription: Does it.\nmetadata:\n  a: 1\n  a: 2\nhooks:\n  Wrong: []\n---\nBody.\n",
    );
    plugin_files(&tree);
    tree
}

fn plugin_files(tree: &Tree) {
    for host in ["claude", "cursor"] {
        tree.file(
            &format!("plugins/shared/.{host}-plugin/plugin.json"),
            r#"{"name": "shared"}"#,
        );
    }
    tree.file(
        "plugins/shared/hooks/hooks.json",
        r#"{"version": 1, "hooks": {"Bogus": [], "stop": [{"command": "true", "timeout": "x"}]}}"#,
    );
    tree.file(
        ".cursor/hooks.json",
        r#"{"hooks": {"stop": [{"type": "agent"}]}}"#,
    );
    tree.file(
        ".claude-plugin/marketplace.json",
        json!({"name": "test-market", "owner": {"name": "Fixture"}, "plugins": [
            {"name": "caller", "source": "./plugins/caller"},
            {"name": "audit", "source": "./plugins/audit"}
        ]})
        .to_string(),
    );
    tree.file(
        "plugins/caller/.claude-plugin/plugin.json",
        r#"{"name": "caller"}"#,
    );
    tree.file(
        "plugins/audit/.claude-plugin/plugin.json",
        r#"{"name": "review"}"#,
    );
    tree.file(
        "plugins/audit/agents/check.md",
        "---\nname: check\ndescription: Checks.\n---\nBody.\n",
    );
    tree.file(
        "plugins/caller/agents/dispatch.md",
        "---\nname: dispatch\ndescription: Dispatches.\ntools: [Read, 'Agent(review:check)']\n---\nBody.\n",
    );
}

#[test]
fn text_output_orders_findings_by_path_line_column_then_rule_code() {
    let tree = mixed_tree();
    let output = tree.cmd().output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8(output.stdout).unwrap(), TEXT);
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}

#[test]
fn json_output_orders_findings_like_text_and_keeps_host_attribution() {
    let tree = mixed_tree();
    let output = tree.cmd().args(["--format", "json"]).output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    let actual: Value = serde_json::from_slice(&output.stdout).unwrap();
    let expected: Value = serde_json::from_str(EXPECTED_JSON).unwrap();
    assert_eq!(actual, expected);
}
