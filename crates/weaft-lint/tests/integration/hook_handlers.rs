//! Hook schema findings for malformed shapes, handler fields and handler kinds.

#![allow(clippy::unwrap_used)]

use crate::support::pin::{repo, scan};

use serde_json::{Value, json};

const CLAUDE: &str = "WLH001 warning claude-code .claude/settings.json";

const CURSOR: &str = "WLH001 warning cursor .cursor/hooks.json";

fn command(extra: &Value) -> Value {
    let mut handler = json!({"type": "command", "command": "true"});
    for (key, value) in extra.as_object().unwrap() {
        handler[key] = value.clone();
    }
    handler
}

fn grouped(event: &str, handler: &Value) -> Value {
    json!({ event: [{"hooks": [handler]}] })
}

/// Check each `(case, hooks, expected)` row against a fresh Claude settings file.
fn assert_claude_rows(rows: &[(&str, Value, &[&str])]) {
    for (case, hooks, expected) in rows {
        let tree = repo();
        tree.file(
            ".claude/settings.json",
            json!({ "hooks": hooks }).to_string(),
        );
        let (code, lines) = scan(&tree, &[]);
        let expected: Vec<String> = expected
            .iter()
            .map(|message| format!("{CLAUDE}: {message}"))
            .collect();
        assert_eq!((code, lines), (0, expected), "{case}");
    }
}

#[test]
fn claude_common_handler_fields_are_type_checked() {
    let at = "SessionStart[0].hooks[0]";
    assert_claude_rows(&[
        (
            "once is not a boolean",
            grouped("SessionStart", &command(&json!({"once": "yes"}))),
            &[&format!("{at}: expected `once` to be a boolean")],
        ),
        (
            "once true is skill-only in settings",
            grouped("SessionStart", &command(&json!({"once": true}))),
            &[&format!(
                "{at}: `once` is only honored in skill frontmatter"
            )],
        ),
        (
            "once false is accepted",
            grouped("SessionStart", &command(&json!({"once": false}))),
            &[],
        ),
        (
            "if, timeout and statusMessage have the wrong type",
            grouped(
                "SessionStart",
                &command(&json!({"if": 5, "timeout": "x", "statusMessage": 3})),
            ),
            &[
                &format!("{at}: expected `if` to be a string"),
                &format!("{at}: expected `timeout` to be a number"),
                &format!("{at}: expected `statusMessage` to be a string"),
            ],
        ),
    ]);
}

#[test]
fn claude_on_failure_must_be_known_and_applies_to_some_handlers() {
    let at = "SessionStart[0].hooks[0]";
    let http = json!({"type": "http", "url": "https://example.test/hook"});
    let mcp = json!({"type": "mcp_tool", "server": "s", "tool": "t"});
    let prompt = json!({"type": "prompt", "prompt": "Check it."});
    let with = |handler: &Value, value: &str| {
        let mut handler = handler.clone();
        handler["onFailure"] = json!(value);
        grouped("SessionStart", &handler)
    };
    assert_claude_rows(&[
        (
            "unknown value on a command",
            grouped("SessionStart", &command(&json!({"onFailure": "nope"}))),
            &[&format!(
                "{at}: expected `onFailure` to be `continue` or `block`"
            )],
        ),
        (
            "block on a command",
            grouped("SessionStart", &command(&json!({"onFailure": "block"}))),
            &[],
        ),
        ("continue on http", with(&http, "continue"), &[]),
        ("block on mcp_tool", with(&mcp, "block"), &[]),
        (
            "block on a prompt handler",
            with(&prompt, "block"),
            &[&format!(
                "{at}: `onFailure` only applies to command, HTTP and MCP tool handlers"
            )],
        ),
    ]);
}

#[test]
fn claude_command_handler_fields_are_checked() {
    let at = "SessionStart[0].hooks[0]";
    assert_claude_rows(&[
        (
            "async flags and shell are invalid",
            grouped(
                "SessionStart",
                &command(&json!({"async": "y", "asyncRewake": 1, "shell": "zsh"})),
            ),
            &[
                &format!("{at}: expected `async` to be a boolean"),
                &format!("{at}: expected `asyncRewake` to be a boolean"),
                &format!("{at}: expected `shell` to be `bash` or `powershell`"),
            ],
        ),
        (
            "unknown key",
            grouped("SessionStart", &command(&json!({"bogus": 1}))),
            &[&format!("{at}: unrecognized hook handler key `bogus`")],
        ),
        (
            "valid async and powershell shell",
            grouped(
                "SessionStart",
                &command(&json!({"async": true, "asyncRewake": false, "shell": "powershell"})),
            ),
            &[],
        ),
    ]);
}

#[test]
fn claude_http_and_mcp_tool_handlers_are_checked() {
    let at = "SessionStart[0].hooks[0]";
    let run = |handler: Value| grouped("SessionStart", &handler);
    assert_claude_rows(&[
        (
            "http without a url",
            run(json!({"type": "http"})),
            &[&format!("{at}: expected a nonempty `url` string")],
        ),
        (
            "http with command-only keys and bad field types",
            run(json!({
                "type": "http", "url": "u", "headers": {"a": 1},
                "allowedEnvVars": ["a", 2], "args": [], "shell": "bash"
            })),
            &[
                &format!("{at}: `args` only applies to command handlers"),
                &format!("{at}: `shell` only applies to command handlers"),
                &format!("{at}: expected `headers` to be an object with string values"),
                &format!("{at}: expected `allowedEnvVars` to be an array of strings"),
            ],
        ),
        (
            "http with valid fields",
            run(json!({
                "type": "http", "url": "u", "headers": {"a": "b"}, "allowedEnvVars": ["A"]
            })),
            &[],
        ),
        (
            "mcp_tool without server and tool, with a list input",
            run(json!({"type": "mcp_tool", "input": []})),
            &[
                &format!("{at}: expected a nonempty `server` string"),
                &format!("{at}: expected a nonempty `tool` string"),
                &format!("{at}: expected `input` to be an object"),
            ],
        ),
        (
            "mcp_tool with an object input",
            run(json!({"type": "mcp_tool", "server": "s", "tool": "t", "input": {"a": 1}})),
            &[],
        ),
    ]);
}

#[test]
fn claude_prompt_agent_and_unknown_handler_types_are_checked() {
    let at = "SessionStart[0].hooks[0]";
    let run = |handler: Value| grouped("SessionStart", &handler);
    assert_claude_rows(&[
        (
            "agent with a blank prompt",
            run(json!({"type": "agent", "prompt": "  "})),
            &[&format!("{at}: expected a nonempty `prompt` string")],
        ),
        (
            "prompt with a model",
            run(json!({"type": "prompt", "prompt": "Check.", "model": "m"})),
            &[],
        ),
        (
            "prompt with an unknown key",
            run(json!({"type": "prompt", "prompt": "Check.", "url": "u"})),
            &[&format!("{at}: unrecognized hook handler key `url`")],
        ),
        (
            "unrecognized handler type",
            run(json!({"type": "weird"})),
            &[&format!("{at}: unrecognized handler type `weird`")],
        ),
    ]);
}

#[test]
fn claude_handler_and_group_shapes_are_checked() {
    assert_claude_rows(&[
        (
            "handler without a type, with a numeric type, and not an object",
            json!({"SessionStart": [{"hooks": [{}, {"type": 5}, 3]}]}),
            &[
                "SessionStart[0].hooks[0]: expected a string handler `type`",
                "SessionStart[0].hooks[1]: expected a string handler `type`",
                "SessionStart[0].hooks[2]: expected a handler object",
            ],
        ),
        (
            "groups that are not matcher group objects",
            json!({"SessionStart": [3, {"matcher": 5, "hooks": []}, {"matcher": "[", "hooks": []}]}),
            &[
                "SessionStart[0]: expected a matcher group object",
                "SessionStart[1]: expected `matcher` to be a string",
                "SessionStart[2]: malformed matcher `[`",
            ],
        ),
        (
            "groups without a hooks array",
            json!({"SessionStart": [{"matcher": "Bash|Edit"}, {"hooks": {}}]}),
            &[
                "SessionStart[0]: expected a `hooks` array in the matcher group",
                "SessionStart[1]: expected a `hooks` array in the matcher group",
            ],
        ),
        (
            "event value is not an array",
            json!({"PostCompact": {}}),
            &["PostCompact: expected an array"],
        ),
        (
            "unknown events",
            json!({"Bad": [], "Stop2": 3}),
            &[
                "Bad: unrecognized hook event for this host",
                "Stop2: unrecognized hook event for this host",
            ],
        ),
    ]);
}

#[test]
fn claude_if_conditions_must_be_single_rules_on_supported_events() {
    let if_on = |event: &str, condition: &str| grouped(event, &command(&json!({"if": condition})));
    let at = "PreToolUse[0].hooks[0]";
    let single = format!("{at}: `if` must contain a single permission rule");
    assert_claude_rows(&[
        (
            "two rules joined by &&",
            if_on("PreToolUse", "Bash(a) && Bash(b)"),
            &[&single],
        ),
        (
            "two rules joined by ||",
            if_on("PreToolUse", "Bash(git *) || Bash(x)"),
            &[&single],
        ),
        (
            "unclosed parenthesis",
            if_on("PreToolUse", "Bash(a"),
            &[&single],
        ),
        (
            "tool name with a space",
            if_on("PreToolUse", "Bash git"),
            &[&single],
        ),
        ("empty condition", if_on("PreToolUse", ""), &[&single]),
        (
            "one rule with a pattern",
            if_on("PreToolUse", "Bash(git *)"),
            &[],
        ),
        ("one bare tool rule", if_on("PostToolUse", "Read"), &[]),
        (
            "rule on an event that ignores conditions",
            if_on("Stop", "Bash(git *)"),
            &[
                "Stop[0].hooks[0]: `if` is unsupported for this event and prevents the hook from running",
            ],
        ),
    ]);
}

#[test]
fn claude_settings_must_be_an_object_with_a_hooks_object() {
    for (case, contents, expected) in [
        (
            "array document",
            "[]",
            vec![format!(
                "{CLAUDE}: Hook configuration: expected a JSON object"
            )],
        ),
        (
            "hooks is an array",
            r#"{"hooks": []}"#,
            vec![format!(
                "{CLAUDE}: Hook configuration: expected `hooks` to be an object"
            )],
        ),
        ("settings without hooks", r#"{"other": 1}"#, vec![]),
    ] {
        let tree = repo();
        tree.file(".claude/settings.json", contents);
        assert_eq!(scan(&tree, &[]), (0, expected), "{case}");
    }
}

#[test]
fn cursor_handlers_are_checked_for_types_and_kinds() {
    let tree = repo();
    tree.file(
        ".cursor/hooks.json",
        json!({"version": 1, "hooks": {
            "stop": [
                {"command": "true", "timeout": "1", "failClosed": "y", "loop_limit": -1, "matcher": "["},
                {"type": "prompt"},
                {"type": "prompt", "prompt": "ok", "model": "m"},
                {"type": "agent", "prompt": "x"},
                {"command": "true", "loop_limit": null},
                {"type": "command", "command": "true", "extra": 1},
                {"type": 7},
                "str"
            ],
            "sessionStart": {},
            "bogus": []
        }})
        .to_string(),
    );
    let expected: Vec<String> = [
        "bogus: unrecognized hook event for this host",
        "sessionStart: expected an array",
        "stop[0]: malformed matcher `[`",
        "stop[0]: expected `timeout` to be a number",
        "stop[0]: expected `failClosed` to be a boolean",
        "stop[0]: expected `loop_limit` to be a nonnegative integer or null",
        "stop[1]: expected a nonempty `prompt` string",
        "stop[3]: unrecognized handler type `agent`",
        "stop[5]: unrecognized hook handler key `extra`",
        "stop[6]: expected a string handler `type`",
        "stop[7]: expected a handler object",
    ]
    .iter()
    .map(|message| format!("{CURSOR}: {message}"))
    .collect();
    assert_eq!(scan(&tree, &[]), (0, expected));
}

#[test]
fn cursor_hook_file_needs_a_positive_version_and_a_hooks_object() {
    for (case, contents, messages) in [
        (
            "zero version and hooks array",
            r#"{"version": 0, "hooks": []}"#,
            &[
                "Hook configuration: expected a positive integer in `version`",
                "Hook configuration: expected `hooks` to be an object",
            ][..],
        ),
        (
            "array document",
            "[1]",
            &["Hook configuration: expected a JSON object"],
        ),
        (
            "version without hooks",
            r#"{"version": 2}"#,
            &["Hook configuration: expected a `hooks` object"],
        ),
        (
            "missing version",
            r#"{"hooks": {}}"#,
            &["Hook configuration: expected a positive integer in `version`"],
        ),
    ] {
        let tree = repo();
        tree.file(".cursor/hooks.json", contents);
        let expected: Vec<String> = messages
            .iter()
            .map(|message| format!("{CURSOR}: {message}"))
            .collect();
        assert_eq!(scan(&tree, &[]), (0, expected), "{case}");
    }
}

#[test]
fn cursor_plugin_hooks_only_support_command_handlers() {
    let tree = repo();
    tree.file("plugins/cp/.cursor-plugin/plugin.json", r#"{"name": "cp"}"#);
    tree.file(
        "plugins/cp/hooks/hooks.json",
        json!({"version": 1, "hooks": {"stop": [
            {"type": "prompt", "prompt": "p"},
            {"type": "command", "command": "true"}
        ]}})
        .to_string(),
    );
    let expected = vec![
        "WLH001 warning cursor plugins/cp/hooks/hooks.json: stop[0]: Cursor plugin hooks only support command handlers"
            .to_owned(),
    ];
    assert_eq!(scan(&tree, &[]), (0, expected));
}

#[test]
fn marketplace_entries_with_local_sources_get_their_hooks_checked() {
    let tree = repo();
    tree.file(
        ".claude-plugin/marketplace.json",
        json!({"name": "m", "owner": {"name": "o"}, "plugins": [
            {"name": "mk", "source": "./plugins/mk", "hooks": {
                "Bogus": [],
                "PreToolUse": [{"hooks": [{"type": "command", "command": "${CLAUDE_PLUGIN_ROOT}/hooks/x.sh", "shell": "bash"}]}]
            }},
            {"name": "remote", "source": "github:a/b", "hooks": {"Bogus": []}},
            {"name": "plain", "source": "./plugins/mk"},
            {"name": "dot", "source": ".", "hooks": {"Nope": []}}
        ]})
        .to_string(),
    );
    let path = ".claude-plugin/marketplace.json";
    let expected: Vec<String> = [
        "WLH001 warning claude-code {}: plugins[0].hooks.Bogus: unrecognized hook event for this host",
        "WLH001 warning claude-code {}: plugins[3].hooks.Nope: unrecognized hook event for this host",
        "WLH002 warning claude-code {}: plugins[0].hooks.PreToolUse[0].hooks[0]: hook script `plugins/mk/hooks/x.sh` is missing",
        "WLH003 warning claude-code {}: plugins[0].hooks.PreToolUse[0].hooks[0]: shell command expands an unquoted hook root",
    ]
    .iter()
    .map(|line| line.replace("{}", path))
    .collect();
    assert_eq!(scan(&tree, &[]), (0, expected));
}

#[test]
fn skill_frontmatter_hooks_are_checked_with_their_events() {
    let tree = repo();
    tree.file(
        ".claude/skills/s/SKILL.md",
        "---\nname: s\ndescription: Does a thing.\nhooks:\n  Stop:\n    - hooks:\n        - type: command\n          command: \"true\"\n          once: true\n  Wrong:\n    - hooks: []\n---\nBody.\n",
    );
    let expected = vec![
        "WLH001 warning claude-code .claude/skills/s/SKILL.md: Wrong: unrecognized hook event for this host"
            .to_owned(),
    ];
    assert_eq!(scan(&tree, &[]), (0, expected));
}

#[test]
fn every_event_of_the_claude_dialect_is_recognized() {
    let dialect = weaft_hosts::capability::CLAUDE_CODE.hook_dialect.unwrap();
    let hooks: serde_json::Map<_, _> = dialect
        .events
        .iter()
        .map(|rule| (rule.name.to_owned(), json!([])))
        .collect();
    assert!(hooks.contains_key("TaskCreated"));
    assert_claude_rows(&[("documented events", Value::Object(hooks), &[])]);
}

#[test]
fn malformed_json_at_a_line_end_has_no_column() {
    let tree = repo();
    tree.file(".claude/settings.json", "{\n");
    let (code, lines) = scan(&tree, &[]);
    assert_eq!(code, 0);
    assert_eq!(
        lines,
        [
            "WLH001 warning claude-code .claude/settings.json:2: Malformed hook JSON: EOF while parsing an object at line 2 column 0"
        ]
    );
}
