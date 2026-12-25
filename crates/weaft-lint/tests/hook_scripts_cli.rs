//! Static checks over hook script contents reached from Claude settings.

#![cfg(unix)]
#![allow(clippy::unwrap_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;
mod pin;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use pin::{repo, scan};
use serde_json::json;

const DIRECT: &str = r#""${CLAUDE_PROJECT_DIR}"/.claude/hooks/"#;

struct Case<'a> {
    name: &'a str,
    event: &'a str,
    /// Text after the hooks directory; the part before it is the quoted project root.
    command: &'a str,
    files: &'a [(&'a str, &'a str)],
    /// Messages after `<event>[0].hooks[0]: `.
    expected: &'a [&'a str],
}

fn run(cases: &[Case]) {
    for case in cases {
        let tree = repo();
        for (name, contents) in case.files {
            let relative = format!(".claude/hooks/{name}");
            tree.file(&relative, contents);
            let path = tree.path().join(&relative);
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        tree.file(
            ".claude/settings.json",
            json!({"hooks": {case.event: [{"hooks": [
                {"type": "command", "command": case.command.replace('@', DIRECT)}
            ]}]}})
            .to_string(),
        );
        let expected: Vec<String> = case
            .expected
            .iter()
            .map(|message| {
                format!(
                    "WLH004 warning claude-code .claude/settings.json: {}[0].hooks[0]: {message}",
                    case.event
                )
            })
            .collect();
        assert_eq!(scan(&tree, &[]), (0, expected), "{}", case.name);
    }
}

#[test]
fn eval_of_hook_input_is_flagged_only_when_input_reaches_it() {
    run(&[
        Case {
            name: "read then eval of the variable",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\nread -r INPUT\neval \"$INPUT\"\n")],
            expected: &["`.claude/hooks/a.sh` line 3 evaluates hook input as shell code"],
        },
        Case {
            name: "eval of command substitution over stdin",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\neval \"$(cat)\"\n")],
            expected: &["`.claude/hooks/a.sh` line 2 evaluates hook input as shell code"],
        },
        Case {
            name: "eval of a redirect from /dev/stdin",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\neval \"$(</dev/stdin)\"\n")],
            expected: &["`.claude/hooks/a.sh` line 2 evaluates hook input as shell code"],
        },
        Case {
            name: "variable captured from cat then evaluated",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\nPAYLOAD=$(cat)\neval \"$PAYLOAD\"\n")],
            expected: &["`.claude/hooks/a.sh` line 3 evaluates hook input as shell code"],
        },
        Case {
            name: "eval of a variable that never saw input",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\neval \"$X\"\n")],
            expected: &[],
        },
        Case {
            name: "eval of a literal after reading input",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\nread -r INPUT\neval \"true\"\n")],
            expected: &[],
        },
    ]);
}

#[test]
fn json_built_from_a_shell_variable_is_flagged_unless_it_is_positional() {
    run(&[
        Case {
            name: "echo with a named variable",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[(
                "a.sh",
                "#!/bin/sh\necho \"{\\\"reason\\\":\\\"$MSG\\\"}\"\n",
            )],
            expected: &[
                "`.claude/hooks/a.sh` line 2 interpolates a shell variable into JSON without escaping",
            ],
        },
        Case {
            name: "printf with a braced variable",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[(
                "a.sh",
                "#!/bin/sh\nprintf \"{\\\"n\\\":\\\"${NAME}\\\"}\"\n",
            )],
            expected: &[
                "`.claude/hooks/a.sh` line 2 interpolates a shell variable into JSON without escaping",
            ],
        },
        Case {
            name: "positional parameter",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\necho \"{\\\"reason\\\":\\\"$1\\\"}\"\n")],
            expected: &[],
        },
        Case {
            name: "constant JSON",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[(
                "a.sh",
                "#!/bin/sh\necho \"{\\\"reason\\\":\\\"done\\\"}\"\n",
            )],
            expected: &[],
        },
    ]);
}

#[test]
fn sourced_scripts_are_followed_only_through_a_resolvable_prefix() {
    let lib = ("lib.sh", "#!/bin/sh\nread -r X\neval \"$X\"\n");
    run(&[
        Case {
            name: "source through the project root after set",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[
                (
                    "a.sh",
                    "#!/bin/sh\nset -e\nsource \"${CLAUDE_PROJECT_DIR}/.claude/hooks/lib.sh\"\n",
                ),
                lib,
            ],
            expected: &["`.claude/hooks/lib.sh` line 3 evaluates hook input as shell code"],
        },
        Case {
            name: "source of a path relative to an unknown directory",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\n. .claude/hooks/lib.sh\n"), lib],
            expected: &[],
        },
        Case {
            name: "source after a directory change",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[
                (
                    "a.sh",
                    "#!/bin/sh\ncd /tmp\nsource \"${CLAUDE_PROJECT_DIR}/.claude/hooks/lib.sh\"\n",
                ),
                lib,
            ],
            expected: &[],
        },
        Case {
            name: "source of a bare file name",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\nsource lib.sh\n"), lib],
            expected: &[],
        },
    ]);
}

#[test]
fn pipefail_truncation_is_flagged_until_pipefail_is_turned_off() {
    let truncation = "`.claude/hooks/a.sh` line 3 truncates a pipeline under `pipefail` without handling its exit status";
    run(&[
        Case {
            name: "head after pipefail, then pipefail off",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[(
                "a.sh",
                "#!/bin/bash\nset -o pipefail\nyes | head -n 1\nset +o pipefail\nyes | head -n 2\n",
            )],
            expected: &[truncation],
        },
        Case {
            name: "exit status handled or tested",
            event: "PreToolUse",
            command: "@a.sh",
            files: &[(
                "a.sh",
                "#!/bin/bash\nset -o pipefail\nif yes | head -n 1; then :; fi\nyes | head -n 1 || true\n",
            )],
            expected: &[],
        },
    ]);
}

#[test]
fn compaction_events_flag_scripts_that_emit_additional_context() {
    run(&[
        Case {
            name: "echoed JSON in a shell script before compaction",
            event: "PreCompact",
            command: "@a.sh",
            files: &[(
                "a.sh",
                "#!/bin/sh\necho \"{\\\"additionalContext\\\":\\\"hi\\\"}\"\n",
            )],
            expected: &[
                "`.claude/hooks/a.sh` line 2 emits `additionalContext`, which this compaction event does not inject",
            ],
        },
        Case {
            name: "jq output in a shell script after compaction",
            event: "PostCompact",
            command: "@a.sh",
            files: &[("a.sh", "#!/bin/sh\njq -n '{\"additionalContext\":\"x\"}'\n")],
            expected: &[
                "`.claude/hooks/a.sh` line 2 emits `additionalContext`, which this compaction event does not inject",
            ],
        },
        Case {
            name: "node script before compaction",
            event: "PreCompact",
            command: "node @emit.js",
            files: &[("emit.js", "console.log('{\"additionalContext\":\"x\"}');\n")],
            expected: &[
                "script `.claude/hooks/emit.js` emits context that this compaction event does not inject",
            ],
        },
        Case {
            name: "the same shell script on an event that injects context",
            event: "SessionStart",
            command: "@a.sh",
            files: &[(
                "a.sh",
                "#!/bin/sh\necho \"{\\\"additionalContext\\\":\\\"hi\\\"}\"\n",
            )],
            expected: &[],
        },
        Case {
            name: "the same node script on an event that injects context",
            event: "SessionStart",
            command: "node @emit.js",
            files: &[("emit.js", "console.log('{\"additionalContext\":\"x\"}');\n")],
            expected: &[],
        },
    ]);
}

#[test]
fn prompt_handlers_on_compaction_events_cannot_inject_additional_context() {
    for (event, expected) in [
        (
            "PreCompact",
            vec![
                "WLH004 warning claude-code .claude/settings.json: PreCompact[0].hooks[0]: this compaction event does not inject `additionalContext` into the conversation".to_owned(),
            ],
        ),
        ("SessionStart", vec![]),
    ] {
        let tree = repo();
        tree.file(
            ".claude/settings.json",
            json!({"hooks": {event: [{"hooks": [
                {"type": "prompt", "prompt": "Return {\"additionalContext\": \"x\"}."}
            ]}]}})
            .to_string(),
        );
        assert_eq!(scan(&tree, &[]), (0, expected), "{event}");
    }
}
