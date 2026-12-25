//! Hook documents that are rejected, and where the error points.

use super::fixtures::*;

#[test]
fn invalid_json_names_the_file() {
    for src in ["", "{\"hooks\": ", "{\"hooks\": {}} trailing"] {
        let err = parse_err(src);
        assert_eq!(err.path, path());
        assert!(err.to_string().contains(SRC_PATH), "{err}");
    }
}

#[test]
fn invalid_escape_before_non_ascii_names_the_file_and_pointer() {
    let src = with_handler("\"type\": \"command\", \"command\": \"a\\\u{e9}.sh\"");
    assert_error_within("escape", &parse_err(&src), "/hooks/Stop/0/hooks/0/command");
}

#[test]
fn malformed_document_and_group_shapes_are_rejected() {
    assert_all_within(&[
        (
            "top level array",
            "[]".into(),
            "",
            "the hooks.json document must be a JSON object",
        ),
        (
            "missing hooks",
            r#"{"description": "d"}"#.into(),
            "",
            "missing the `hooks` object",
        ),
        (
            "hooks is an array",
            r#"{"hooks": []}"#.into(),
            "",
            "`hooks` must be a JSON object",
        ),
        (
            "hooks is null",
            r#"{"hooks": null}"#.into(),
            "",
            "`hooks` must be a JSON object",
        ),
        (
            "event is an object",
            r#"{"hooks": {"Stop": {}}}"#.into(),
            "/hooks",
            "event `Stop` must be an array of groups",
        ),
        (
            "group is a number",
            r#"{"hooks": {"Stop": [1]}}"#.into(),
            "/hooks/Stop",
            "a hook group must be a JSON object",
        ),
        (
            "group without hooks",
            r#"{"hooks": {"Stop": [{"matcher": ""}]}}"#.into(),
            "/hooks/Stop/0",
            "a hook group needs a `hooks` array",
        ),
        (
            "group hooks is an object",
            r#"{"hooks": {"Stop": [{"hooks": {}}]}}"#.into(),
            "/hooks/Stop/0",
            "`hooks` must be an array of handlers",
        ),
    ]);
}

#[test]
fn malformed_handler_shapes_are_rejected() {
    assert_all_within(&[
        (
            "handler is a string",
            r#"{"hooks": {"Stop": [{"hooks": ["x.sh"]}]}}"#.into(),
            "/hooks/Stop/0/hooks",
            "a hook handler must be a JSON object",
        ),
        (
            "handler without type",
            with_handler(r#""command": "x.sh""#),
            H,
            "a hook handler needs a string `type`",
        ),
        (
            "type is a number",
            with_handler(r#""type": 1, "command": "x.sh""#),
            H,
            "`type` must be a string",
        ),
        (
            "command handler without command",
            with_handler(r#""type": "command""#),
            H,
            "a `command` handler needs a nonblank string `command`",
        ),
        (
            "blank command",
            with_handler(r#""type": "command", "command": "  ""#),
            H,
            "a `command` handler needs a nonblank string `command`",
        ),
        (
            "command is a number",
            with_handler(r#""type": "command", "command": 5"#),
            H,
            "a `command` handler needs a nonblank string `command`",
        ),
    ]);
}

#[test]
fn duplicate_members_are_rejected_at_every_depth() {
    let cases = [
        (
            "document",
            r#"{"hooks": {}, "hooks": {}}"#.to_owned(),
            "",
            "hooks",
        ),
        (
            "event",
            r#"{"hooks": {"Stop": [], "Stop": []}}"#.to_owned(),
            "/hooks",
            "Stop",
        ),
        (
            "group",
            r#"{"hooks": {"Stop": [{"matcher": "a", "matcher": "b", "hooks": []}]}}"#.to_owned(),
            "/hooks/Stop/0",
            "matcher",
        ),
        (
            "handler",
            with_handler(r#""type": "command", "command": "a.sh", "command": "b.sh""#),
            H,
            "command",
        ),
        (
            "nested input",
            with_handler(
                r#""type": "mcp_tool", "server": "s", "tool": "t", "input": {"dupe": 1, "dupe": 2}"#,
            ),
            "/hooks/Stop/0/hooks/0/input",
            "dupe",
        ),
        (
            "route host",
            with_targets(r#"{"codex": {"drop": true}, "codex": {"drop": true}}"#),
            "/hooks/Stop/0/hooks/0/targets",
            "codex",
        ),
        (
            "route action",
            with_targets(r#"{"codex": {"event": "Stop", "event": "Stop"}}"#),
            "/hooks/Stop/0/hooks/0/targets/codex",
            "event",
        ),
    ];
    for (label, src, within, key) in cases {
        let err = parse_err(&src);
        assert_error_within(label, &err, within);
        assert!(err.message.contains(key), "{label}: {}", err.message);
    }
}

#[test]
fn ill_typed_recognized_controls_are_rejected() {
    const POSITIVE: &str = "`timeout` must be a positive integer";
    let handler =
        |extra: &str| with_handler(&format!(r#""type": "command", "command": "x.sh", {extra}"#));
    let mut cases: Vec<(&str, String, &str, &str)> = [
        ("if", r#""if": 1"#, "`if` must be a string"),
        ("timeout zero", r#""timeout": 0"#, POSITIVE),
        ("timeout negative", r#""timeout": -5"#, POSITIVE),
        ("timeout fraction", r#""timeout": 1.5"#, POSITIVE),
        ("timeout string", r#""timeout": "10""#, POSITIVE),
        (
            "statusMessage",
            r#""statusMessage": 1"#,
            "`statusMessage` must be a string",
        ),
        ("async", r#""async": "yes""#, "`async` must be a boolean"),
        (
            "asyncRewake",
            r#""asyncRewake": 1"#,
            "`asyncRewake` must be a boolean",
        ),
        ("once", r#""once": "true""#, "`once` must be a boolean"),
        (
            "shell",
            r#""shell": "zsh""#,
            "`shell` must be `bash` or `powershell`",
        ),
        (
            "args string",
            r#""args": "a b""#,
            "`args` must be an array of strings",
        ),
        (
            "args numbers",
            r#""args": [1]"#,
            "`args` must be an array of strings",
        ),
        (
            "onFailure",
            r#""onFailure": "retry""#,
            "`onFailure` must be `continue` or `block`",
        ),
    ]
    .into_iter()
    .map(|(label, extra, message)| (label, handler(extra), H, message))
    .collect();
    cases.push((
        "matcher",
        r#"{"hooks": {"Stop": [{"matcher": 1, "hooks": []}]}}"#.into(),
        "/hooks/Stop/0",
        "`matcher` must be a string",
    ));
    cases.push((
        "description",
        r#"{"description": 1, "hooks": {}}"#.into(),
        "",
        "`description` must be a string",
    ));
    assert_all_within(&cases);
}

const TARGETS: &str = "/hooks/Stop/0/hooks/0/targets";

#[test]
fn route_container_violations_are_rejected() {
    assert_all_within(&[
        (
            "targets is an array",
            with_targets("[]"),
            H,
            "`targets` must be a JSON object",
        ),
        (
            "unknown host id",
            with_targets(r#"{"vscode": {"drop": true}}"#),
            TARGETS,
            "`vscode` is not a registered host; known hosts: claude-code, cursor, agents-md, opencode, codex, antigravity, pi",
        ),
        (
            "action is a string",
            with_targets(r#"{"codex": "drop"}"#),
            TARGETS,
            "a route must be a JSON object",
        ),
        (
            "empty action",
            with_targets(r#"{"codex": {}}"#),
            TARGETS,
            "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
        ),
        (
            "excluded host still validated",
            with_targets(r#"{"cursor": {"event": 1}}"#),
            TARGETS,
            "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
        ),
    ]);
}

#[test]
fn plain_action_violations_are_rejected() {
    assert_all_within(&[
        (
            "two members",
            with_targets(r#"{"codex": {"drop": true, "event": "Stop"}}"#),
            TARGETS,
            "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
        ),
        (
            "drop false",
            with_targets(r#"{"codex": {"drop": false}}"#),
            TARGETS,
            "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
        ),
        (
            "drop string",
            with_targets(r#"{"codex": {"drop": "true"}}"#),
            TARGETS,
            "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
        ),
        (
            "event number",
            with_targets(r#"{"codex": {"event": 1}}"#),
            TARGETS,
            "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
        ),
        (
            "matcher beside event",
            with_targets(r#"{"codex": {"event": "Stop", "matcher": "Bash"}}"#),
            TARGETS,
            "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
        ),
        (
            "unknown action",
            with_targets(r#"{"codex": {"move": "Stop"}}"#),
            TARGETS,
            "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
        ),
    ]);
}

#[test]
fn replace_action_violations_are_rejected() {
    let codex = "/hooks/Stop/0/hooks/0/targets/codex";
    let replace = |inner: &str| with_targets(&format!(r#"{{"codex": {{"replace": {inner}}}}}"#));
    assert_all_within(&[
        (
            "replace is a string",
            replace(r#""Stop""#),
            codex,
            "`replace` must be a JSON object",
        ),
        (
            "replace without event",
            replace(r#"{"handler": {"type": "command", "command": "n.sh"}}"#),
            codex,
            "`replace` needs a string `event` and an object `handler`",
        ),
        (
            "replace without handler",
            replace(r#"{"event": "Stop"}"#),
            codex,
            "`replace` needs a string `event` and an object `handler`",
        ),
        (
            "replace extra member",
            replace(
                r#"{"event": "Stop", "handler": {"type": "command", "command": "n.sh"}, "timeout": 5}"#,
            ),
            codex,
            "`replace` admits only `event`, `matcher` and `handler`, not `timeout`",
        ),
        (
            "replace matcher number",
            replace(r#"{"event": "Stop", "matcher": 1, "handler": {"command": "n.sh"}}"#),
            codex,
            "`replace.matcher` must be a string",
        ),
        (
            "replace handler string",
            replace(r#"{"event": "Stop", "handler": "n.sh"}"#),
            codex,
            "`replace.handler` must be a JSON object",
        ),
        (
            "nested targets in replacement",
            replace(
                r#"{"event": "Stop", "handler": {"type": "command", "command": "n.sh", "targets": {"codex": {"drop": true}}}}"#,
            ),
            codex,
            "a replacement handler is native and cannot carry `targets`",
        ),
    ]);
}

#[test]
fn ill_typed_replacement_controls_are_rejected() {
    let handler = "/hooks/Stop/0/hooks/0/targets/codex/replace/handler";
    let replace = |control: &str| {
        with_targets(&format!(
            r#"{{"codex": {{"replace": {{"event": "Stop", "handler": {{"type": "command", "command": "n.sh", {control}}}}}}}}}"#
        ))
    };
    for (control, key) in [
        (r#""timeout": "30""#, "timeout"),
        (r#""timeout": 0"#, "timeout"),
        (r#""async": "yes""#, "async"),
    ] {
        let err = parse_err(&replace(control));
        assert_eq!(err.pointer, format!("{handler}/{key}"), "{control}");
        assert_error_within(control, &err, handler);
    }
}

#[test]
fn misplaced_targets_are_rejected() {
    assert_all_within(&[
        (
            "group targets",
            r#"{"hooks": {"Stop": [{"targets": {"codex": {"drop": true}}, "hooks": [{"type": "command", "command": "x.sh"}]}]}}"#.into(),
            "/hooks/Stop/0",
            "`targets` belongs on a handler, not here",
        ),
        (
            "document targets",
            r#"{"hooks": {}, "targets": {"codex": {"drop": true}}}"#.into(),
            "",
            "`targets` belongs on a handler, not here",
        ),
    ]);
}
