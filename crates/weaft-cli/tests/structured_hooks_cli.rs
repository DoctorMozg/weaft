//! Structured plugin hooks through directory build, host ZIP, preview, compiler lint and tokens
//! (ADR-0027 D6, ADR-0028 D7).

#[expect(dead_code, reason = "this suite uses only part of the shared fixture")]
mod zip_support;

use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use zip_support::files::{Inventory, Scratch, write};
use zip_support::{read_stored_zip, weaft};

const BOTH: &str = "claude-code, codex";
const HOSTS: [&str; 2] = ["claude-code", "codex"];
const MEMO_HOOKS: &str = "plugins/memo/hooks/hooks.json";
const PLUGIN_INFO: &str = "version: 1.0.0\ndescription: Memory hooks.\nauthor: {name: Fixture}\n";
const SCRIPT: &str = "#!/bin/sh\nexit 0\n";
const NOTICE: &str = "warning[WLH005 hook-route]: ";
const FAILURE: &str = "error[WLH006 hook-translation-failed]: ";

// Canonical (2-space, source-ordered) hook documents: authored sources with D7 `targets`, and the
// bytes each host must emit. `*_STRIPPED` is the source minus compiler keys (Claude identity).
const REPLACE_OTHER: &str = r#"{
  "description": "Journals answered questions.",
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "AskUserQuestion",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/journal-capture.sh",
            "timeout": 10,
            "targets": {
              "codex": {
                "replace": {
                  "event": "UserPromptSubmit",
                  "handler": {
                    "type": "command",
                    "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/prompt-journal.sh",
                    "timeout": 10
                  }
                }
              }
            }
          }
        ]
      }
    ]
  }
}
"#;

const REPLACE_OTHER_CODEX: &str = r#"{
  "description": "Journals answered questions.",
  "hooks": {
    "UserPromptSubmit": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/prompt-journal.sh",
            "timeout": 10
          }
        ]
      }
    ]
  }
}
"#;

const REPLACE_SAME: &str = r#"{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Write",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh",
            "timeout": 30,
            "targets": {
              "codex": {
                "replace": {
                  "event": "PostToolUse",
                  "matcher": "apply_patch",
                  "handler": {
                    "type": "command",
                    "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/patch-normalize.sh",
                    "timeout": 30
                  }
                }
              }
            }
          }
        ]
      }
    ]
  }
}
"#;

const REPLACE_SAME_CODEX: &str = r#"{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "apply_patch",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/patch-normalize.sh",
            "timeout": 30
          }
        ]
      }
    ]
  }
}
"#;

const DROP: &str = r#"{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/bash-guard.sh",
            "timeout": 5,
            "targets": {
              "claude-code": {
                "drop": true
              }
            }
          }
        ]
      }
    ],
    "SessionStart": [
      {
        "matcher": "startup",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-brief.sh",
            "timeout": 20,
            "targets": {
              "codex": {
                "drop": true
              }
            }
          },
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-log.sh",
            "timeout": 20
          }
        ]
      }
    ]
  }
}
"#;

const DROP_CLAUDE: &str = r#"{
  "hooks": {
    "SessionStart": [
      {
        "matcher": "startup",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-brief.sh",
            "timeout": 20
          },
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-log.sh",
            "timeout": 20
          }
        ]
      }
    ]
  }
}
"#;

const DROP_CODEX: &str = r#"{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/bash-guard.sh",
            "timeout": 5
          }
        ]
      }
    ],
    "SessionStart": [
      {
        "matcher": "startup",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-log.sh",
            "timeout": 20
          }
        ]
      }
    ]
  }
}
"#;

const NOOP: &str = r#"{
  "hooks": {
    "SessionStart": [
      {
        "matcher": "resume",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-restore.sh",
            "timeout": 15,
            "targets": {
              "claude-code": {
                "event": "SessionStart"
              },
              "codex": {
                "event": "SessionStart"
              }
            }
          }
        ]
      }
    ]
  }
}
"#;

const REPLACE_OTHER_STRIPPED: &str = r#"{
  "description": "Journals answered questions.",
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "AskUserQuestion",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/journal-capture.sh",
            "timeout": 10
          }
        ]
      }
    ]
  }
}
"#;

const REPLACE_SAME_STRIPPED: &str = r#"{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Write",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh",
            "timeout": 30
          }
        ]
      }
    ]
  }
}
"#;

const NOOP_STRIPPED: &str = r#"{
  "hooks": {
    "SessionStart": [
      {
        "matcher": "resume",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-restore.sh",
            "timeout": 15
          }
        ]
      }
    ]
  }
}
"#;

const TWO_ACTIONS_SOURCE: &str = r#"{
  "description": "Journals answered questions.",
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/bash-guard.sh",
            "timeout": 5,
            "targets": {
              "codex": {
                "drop": true
              }
            }
          }
        ]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "AskUserQuestion",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/journal-capture.sh",
            "timeout": 10,
            "targets": {
              "codex": {
                "replace": {
                  "event": "UserPromptSubmit",
                  "handler": {
                    "type": "command",
                    "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/prompt-journal.sh",
                    "timeout": 10
                  }
                }
              }
            }
          }
        ]
      }
    ]
  }
}
"#;

const TWO_ACTIONS_STRIPPED: &str = r#"{
  "description": "Journals answered questions.",
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/bash-guard.sh",
            "timeout": 5
          }
        ]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "AskUserQuestion",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/journal-capture.sh",
            "timeout": 10
          }
        ]
      }
    ]
  }
}
"#;

/// A plugin collection in a scratch directory, driven through the real `weaft` binary.
struct Collection {
    scratch: Scratch,
}

impl Collection {
    fn new(hosts: &str, lint: &str) -> Self {
        let collection = Self {
            scratch: Scratch::new(),
        };
        collection.manifest(hosts, lint);
        collection
    }

    fn manifest(&self, hosts: &str, lint: &str) {
        self.write(
            "weaft.yaml",
            format!(
                "name: hook-fixture\nversion: 0.1.0\ntargets: {{supported: [{hosts}]}}\nplugins_dir: plugins\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\n{lint}"
            ),
        );
    }

    fn root(&self) -> &Path {
        &self.scratch.0
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        write(&self.root().join(path), content);
    }

    /// A hooks plugin: manifest, `hooks/hooks.json` and the named `scripts/` files.
    fn plugin(&self, name: &str, hooks: &str, scripts: &[&str]) {
        self.write(&format!("plugins/{name}/plugin.yaml"), PLUGIN_INFO);
        self.write(&format!("plugins/{name}/hooks/hooks.json"), hooks);
        for script in scripts {
            self.write(&format!("plugins/{name}/scripts/{script}"), SCRIPT);
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        weaft()
            .current_dir(self.root())
            .args(args)
            .args(["--manifest-path", "weaft.yaml"])
            .output()
            .unwrap()
    }

    fn read(&self, path: &str) -> Vec<u8> {
        fs::read(self.root().join(path)).unwrap_or_else(|error| panic!("read {path}: {error}"))
    }

    fn exists(&self, path: &str) -> bool {
        self.root().join(path).symlink_metadata().is_ok()
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).replace('\\', "/")
}

/// Raw stdout: preview bodies hold JSON escapes, so backslashes stay as written.
fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn log(out: &Output) -> String {
    format!(
        "status {:?}\n--- stdout\n{}\n--- stderr\n{}",
        out.status.code(),
        stdout(out),
        stderr(out)
    )
}

fn succeeded(out: &Output, what: &str) {
    assert!(out.status.success(), "{what} failed\n{}", log(out));
}

fn failed(out: &Output, what: &str) {
    assert!(
        !out.status.success(),
        "{what} unexpectedly succeeded\n{}",
        log(out)
    );
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// What an admitted route does to one handler, as the stable WLH005 outcome segment names it.
enum Outcome {
    Replaced(&'static str, Option<&'static str>),
    Withdrawn,
}

/// One expected route notice: host, authored event/matcher, handler pointer and outcome.
struct Notice {
    host: &'static str,
    event: &'static str,
    matcher: Option<&'static str>,
    pointer: &'static str,
    outcome: Outcome,
}

impl Notice {
    /// The stable WLH005 line prefix (docs/src/rules/wlh005.md):
    /// `[<plugin>] <host>: hook `E`[ matcher `m`] at <ptr> <outcome>`.
    fn prefix(&self, plugin: &str) -> String {
        let matcher = self
            .matcher
            .map_or_else(String::new, |m| format!(" matcher `{m}`"));
        let outcome = match self.outcome {
            Outcome::Withdrawn => "withdrawn (drop)".to_owned(),
            Outcome::Replaced(event, None) => format!("replaced on `{event}`"),
            Outcome::Replaced(event, Some(m)) => {
                format!("replaced on `{event}` with matcher `{m}`")
            },
        };
        format!(
            "{NOTICE}[{plugin}] {}: hook `{}`{matcher} at {} {outcome}",
            self.host, self.event, self.pointer
        )
    }

    fn matches(&self, plugin: &str, line: &str) -> bool {
        let Some(rest) = line.strip_prefix(&self.prefix(plugin)) else {
            return false;
        };
        let withdrawn = matches!(self.outcome, Outcome::Withdrawn);
        // Drop wording only on drops, no undeclared destination matcher, and the source location.
        line.contains("withdrawn (drop)") == withdrawn
            && !rest.starts_with(" with matcher")
            && line.contains(&format!("plugins/{plugin}/hooks/hooks.json"))
    }
}

/// An admitted-route fixture: one plugin `memo`, its authored source and per-host output.
struct Scenario {
    source: &'static str,
    scripts: &'static [&'static str],
    claude: &'static str,
    codex: &'static str,
    notices: &'static [Notice],
}

impl Scenario {
    fn emitted(&self, host: &str) -> &'static str {
        if host == "codex" {
            self.codex
        } else {
            self.claude
        }
    }
}

const REPLACE_OTHER_EVENT: Scenario = Scenario {
    source: REPLACE_OTHER,
    scripts: &["journal-capture.sh", "prompt-journal.sh"],
    claude: REPLACE_OTHER_STRIPPED,
    codex: REPLACE_OTHER_CODEX,
    notices: &[Notice {
        host: "codex",
        event: "PostToolUse",
        matcher: Some("AskUserQuestion"),
        pointer: "/hooks/PostToolUse/0/hooks/0",
        outcome: Outcome::Replaced("UserPromptSubmit", None),
    }],
};

const REPLACE_SAME_EVENT: Scenario = Scenario {
    source: REPLACE_SAME,
    scripts: &["frontmatter-normalize.sh", "patch-normalize.sh"],
    claude: REPLACE_SAME_STRIPPED,
    codex: REPLACE_SAME_CODEX,
    notices: &[Notice {
        host: "codex",
        event: "PostToolUse",
        matcher: Some("Write"),
        pointer: "/hooks/PostToolUse/0/hooks/0",
        outcome: Outcome::Replaced("PostToolUse", Some("apply_patch")),
    }],
};

const DROPS: Scenario = Scenario {
    source: DROP,
    scripts: &["bash-guard.sh", "session-brief.sh", "session-log.sh"],
    claude: DROP_CLAUDE,
    codex: DROP_CODEX,
    notices: &[
        Notice {
            host: "claude-code",
            event: "PreToolUse",
            matcher: Some("Bash"),
            pointer: "/hooks/PreToolUse/0/hooks/0",
            outcome: Outcome::Withdrawn,
        },
        Notice {
            host: "codex",
            event: "SessionStart",
            matcher: Some("startup"),
            pointer: "/hooks/SessionStart/0/hooks/0",
            outcome: Outcome::Withdrawn,
        },
    ],
};

const SAME_EVENT_MOVE: Scenario = Scenario {
    source: NOOP,
    scripts: &["session-restore.sh"],
    claude: NOOP_STRIPPED,
    codex: NOOP_STRIPPED,
    notices: &[],
};

/// Two admitted actions on Codex in one file: a drop and a replacement onto another event.
const TWO_ACTIONS: Scenario = Scenario {
    source: TWO_ACTIONS_SOURCE,
    scripts: &["bash-guard.sh", "journal-capture.sh", "prompt-journal.sh"],
    claude: TWO_ACTIONS_STRIPPED,
    codex: REPLACE_OTHER_CODEX,
    notices: &[
        Notice {
            host: "codex",
            event: "PreToolUse",
            matcher: Some("Bash"),
            pointer: "/hooks/PreToolUse/0/hooks/0",
            outcome: Outcome::Withdrawn,
        },
        Notice {
            host: "codex",
            event: "PostToolUse",
            matcher: Some("AskUserQuestion"),
            pointer: "/hooks/PostToolUse/0/hooks/0",
            outcome: Outcome::Replaced("UserPromptSubmit", None),
        },
    ],
};

/// Every rendered route notice, whatever its prefix, but not a WLF001 config error naming it.
fn notice_lines(log: &str) -> Vec<&str> {
    log.lines()
        .filter(|line| line.contains("WLH005 hook-route") && !line.starts_with("error[WLF001 "))
        .collect()
}

/// Exactly one line per expected notice (restricted to `hosts`) and no other route notice.
fn assert_notices(log: &str, expected: &[Notice], hosts: &[&str], what: &str) {
    assert_plugin_notices(log, "memo", expected, hosts, what);
}

fn assert_plugin_notices(log: &str, plugin: &str, expected: &[Notice], hosts: &[&str], what: &str) {
    let expected: Vec<_> = expected
        .iter()
        .filter(|notice| hosts.contains(&notice.host))
        .collect();
    let lines = notice_lines(log);
    assert_eq!(
        lines.len(),
        expected.len(),
        "{what}: route notice count\n{log}"
    );
    for notice in expected {
        let matching = lines
            .iter()
            .filter(|line| notice.matches(plugin, line))
            .count();
        assert_eq!(
            matching,
            1,
            "{what}: one notice starting `{}`\n{log}",
            notice.prefix(plugin)
        );
    }
}

/// The text of one preview section, without the trailing blank lines `preview` adds.
fn preview_body<'a>(stdout: &'a str, path: &str) -> Option<&'a str> {
    let header = format!("# === {path} ===\n");
    let rest = &stdout[stdout.find(&header)? + header.len()..];
    let end = rest.find("\n# === ").unwrap_or(rest.len());
    Some(rest[..end].trim_end_matches('\n'))
}

fn zip_member(archive: &Inventory, path: &str) -> Option<String> {
    archive
        .get(path)
        .cloned()
        .flatten()
        .map(|bytes| text(&bytes))
}

/// Run all four commands for `scenario` and check exit, notices and emitted bytes.
fn check_admitted(scenario: &Scenario, lint_config: &str) {
    let project = Collection::new(BOTH, lint_config);
    project.plugin("memo", scenario.source, scenario.scripts);
    let context = format!("config {lint_config:?}");

    let built = project.run(&["build", "--out", "out"]);
    succeeded(&built, &format!("directory build, {context}"));
    assert_notices(&stderr(&built), scenario.notices, &HOSTS, "build");
    assert!(
        !stderr(&built).contains("[WLF001 "),
        "{context}\n{}",
        log(&built)
    );
    for host in HOSTS {
        assert_eq!(
            text(&project.read(&format!("out/{host}/{MEMO_HOOKS}"))),
            scenario.emitted(host),
            "{host} directory hook bytes, {context}"
        );
    }

    for host in HOSTS {
        let zipped = project.run(&["build", "--zip", "--target", host, "--out", "zip"]);
        succeeded(&zipped, &format!("{host} ZIP, {context}"));
        assert_notices(&stderr(&zipped), scenario.notices, &[host], "host ZIP");
        assert!(
            !stderr(&zipped).contains("[WLF001 "),
            "{context}\n{}",
            log(&zipped)
        );
        let archive = read_stored_zip(&project.root().join(format!("zip/{host}.zip")));
        assert_eq!(
            zip_member(&archive, MEMO_HOOKS).as_deref(),
            Some(scenario.emitted(host)),
            "{host} ZIP hook member, {context}"
        );

        let preview = project.run(&["preview", "--target", host]);
        succeeded(&preview, &format!("{host} preview, {context}"));
        assert_notices(&stderr(&preview), scenario.notices, &[host], "preview");
        assert!(
            !stderr(&preview).contains("[WLF001 "),
            "{context}\n{}",
            log(&preview)
        );
        assert!(
            !stdout(&preview).contains("WLH005"),
            "route notices stay off the preview body\n{}",
            log(&preview)
        );
        assert_eq!(
            preview_body(&stdout(&preview), MEMO_HOOKS),
            Some(scenario.emitted(host).trim_end_matches('\n')),
            "{host} preview hook body, {context}"
        );
    }

    check_lint(&project, scenario, &context);
}

/// Compiler lint, plain and strict: notices stay delivered and nothing fails.
fn check_lint(project: &Collection, scenario: &Scenario, context: &str) {
    for strict in [false, true] {
        let mut args = vec!["lint"];
        if strict {
            args.push("--strict");
        }
        let linted = project.run(&args);
        assert_eq!(
            linted.status.code(),
            Some(0),
            "lint (strict {strict}), {context}\n{}",
            log(&linted)
        );
        let log = stderr(&linted);
        assert_notices(&log, scenario.notices, &HOSTS, "compiler lint");
        // The `hook:hooks` allowance selector resolves to the hook artifact, so no WLF004.
        assert!(!log.contains("[WLF004 "), "{context}\n{log}");
        // Routes the wired hosts read are never reported as unread.
        let unread: Vec<_> = log
            .lines()
            .filter(|line| line.contains("[WLC003 ") || line.contains("[WLC005 "))
            .filter(|line| line.contains("/targets/claude-code") || line.contains("/targets/codex"))
            .collect();
        assert!(unread.is_empty(), "{context}: {unread:?}\n{log}");
        // A route notice never becomes a failure, and configuring WLH005 is accepted without effect.
        let errors: Vec<_> = log
            .lines()
            .filter(|line| line.starts_with("error["))
            .collect();
        assert!(errors.is_empty(), "{context}: {errors:?}\n{log}");
        assert!(!log.contains("[WLF001 "), "{context}\n{log}");
    }
}

#[test]
fn codex_replacement_onto_another_event_is_admitted_with_one_notice_per_command() {
    check_admitted(&REPLACE_OTHER_EVENT, "");
}

#[test]
fn codex_same_event_replacement_changes_the_command_with_one_notice_per_command() {
    check_admitted(&REPLACE_SAME_EVENT, "");
}

#[test]
fn explicit_drops_withdraw_handlers_with_one_notice_per_host_and_command() {
    check_admitted(&DROPS, "");
}

#[test]
fn same_event_plain_move_keeps_identity_bytes_without_notices() {
    check_admitted(&SAME_EVENT_MOVE, "");
}

#[test]
fn two_admitted_actions_on_one_host_draw_two_distinct_notices() {
    check_admitted(&TWO_ACTIONS, "");
}

#[test]
fn route_notices_survive_rule_and_category_levels_allowances_and_strict_lint() {
    // Configuring WLH005 by ID is accepted and has no effect (ADR-0028 D5).
    let configs = [
        "lint:\n  rules: {WLH005: off}\n  allow: {WLH005: [hook:hooks]}\n",
        "lint:\n  rules: {WLH: off}\n  allow: {WLH: [hook:hooks]}\n",
        "lint:\n  rules: {WLH005: error}\n  allow: {WLH005: [hook:hooks]}\n",
        "lint:\n  rules: {WLH: error}\n  allow: {WLH: [hook:hooks]}\n",
    ];
    for scenario in [&REPLACE_OTHER_EVENT, &REPLACE_SAME_EVENT, &DROPS] {
        for config in configs {
            check_admitted(scenario, config);
        }
    }

    // Other non-configurable rules keep their WLF001 config error.
    let project = Collection::new(BOTH, "lint:\n  rules: {WLB003: off}\n");
    project.plugin("memo", DROPS.source, DROPS.scripts);
    let linted = project.run(&["lint"]);
    assert_eq!(linted.status.code(), Some(1), "{}", log(&linted));
    let log = stderr(&linted);
    let config_errors: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with("error[WLF001 "))
        .collect();
    assert_eq!(config_errors.len(), 1, "{log}");
    assert!(config_errors[0].contains("WLB003"), "{log}");
}

/// Clean source: both hosts translate by identity (Codex maps `Write` to `apply_patch`).
const CLEAN: &str = r#"{"hooks":{"PostToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh","timeout":30}]}],"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/handoff-stop.sh","timeout":10}]}]}}"#;

/// Claude Code admits no move pair, so its move fails; its admitted drop draws no notice, while
/// Codex (later in registry order) drops `handoff-stop.sh` and keeps `stop-log.sh`.
const CLAUDE_FAILS: &str = r#"{"hooks":{"PostToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh","timeout":30,"targets":{"claude-code":{"event":"Stop"}}}]}],"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/handoff-stop.sh","timeout":10,"targets":{"codex":{"drop":true}}},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":10,"targets":{"claude-code":{"drop":true}}}]}]}}"#;
const FAILING_SCRIPTS: &[&str] = &["frontmatter-normalize.sh", "handoff-stop.sh", "stop-log.sh"];

fn failure_lines<'a>(log: &'a str, host: &str) -> Vec<&'a str> {
    log.lines()
        .filter(|line| line.starts_with(FAILURE) && line.contains(host))
        .collect()
}

fn assert_claude_failure(log: &str) {
    let lines = failure_lines(log, "claude-code");
    assert_eq!(lines.len(), 1, "{log}");
    for fact in ["[memo]", MEMO_HOOKS, "/hooks/PostToolUse/0/hooks/0"] {
        assert!(lines[0].contains(fact), "WLH006 names {fact}\n{log}");
    }
    assert!(
        notice_lines(log)
            .iter()
            .all(|line| line.starts_with(NOTICE) && !line.contains("claude-code")),
        "a failed host gets no route notice\n{log}"
    );
}

fn assert_codex_published(project: &Collection, out: &str) {
    let codex = text(&project.read(&format!("{out}/codex/{MEMO_HOOKS}")));
    assert!(
        codex.contains("stop-log.sh") && !codex.contains("handoff-stop.sh"),
        "{codex}"
    );
    assert!(codex.contains("\"apply_patch\""), "{codex}");
}

#[test]
fn unverified_route_fails_its_host_while_a_later_clean_host_publishes() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", CLAUDE_FAILS, FAILING_SCRIPTS);

    let codex_drop = [Notice {
        host: "codex",
        event: "Stop",
        matcher: None,
        pointer: "/hooks/Stop/0/hooks/0",
        outcome: Outcome::Withdrawn,
    }];

    let built = project.run(&["build", "--out", "out"]);
    failed(&built, "directory build");
    assert_claude_failure(&stderr(&built));
    assert_notices(&stderr(&built), &codex_drop, &HOSTS, "build");
    assert!(!project.exists(&format!("out/claude-code/{MEMO_HOOKS}")));
    assert_codex_published(&project, "out");

    let linted = project.run(&["lint"]);
    failed(&linted, "compiler lint");
    assert_claude_failure(&stderr(&linted));
    // Lint continues to Codex after the Claude Code failure.
    assert_notices(&stderr(&linted), &codex_drop, &HOSTS, "lint");
}

/// A directory tree with link targets recorded, so links are compared rather than followed.
#[derive(Debug, PartialEq, Eq)]
enum Node {
    Dir,
    File(Vec<u8>),
    Link(PathBuf),
}

fn snapshot(root: &Path) -> BTreeMap<String, Node> {
    fn walk(dir: &Path, prefix: &str, nodes: &mut BTreeMap<String, Node>) {
        let entries =
            fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display()));
        for entry in entries {
            let entry = entry.unwrap();
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type().unwrap();
            if kind.is_symlink() {
                nodes.insert(name, Node::Link(fs::read_link(entry.path()).unwrap()));
            } else if kind.is_dir() {
                nodes.insert(format!("{name}/"), Node::Dir);
                walk(&entry.path(), &format!("{name}/"), nodes);
            } else {
                nodes.insert(name, Node::File(fs::read(entry.path()).unwrap()));
            }
        }
    }
    assert!(root.is_dir(), "snapshot root {} must exist", root.display());
    let mut nodes = BTreeMap::new();
    walk(root, "", &mut nodes);
    nodes
}

const MAPPED_DIRECTORY_BUILD: &[&str] = &["build", "--out", "out", "--sourcemap"];
const CLAUDE_HOOK_ZIP_BUILD: &[&str] =
    &["build", "--zip", "--target", "claude-code", "--out", "out"];

fn unexpected_route_notices(project: &Collection, fatal_render: bool) -> Vec<String> {
    let mut failures = Vec::new();
    for (command, args) in [
        ("directory", MAPPED_DIRECTORY_BUILD),
        ("ZIP", CLAUDE_HOOK_ZIP_BUILD),
        ("preview", &["preview", "--target", "claude-code"][..]),
        ("lint", &["lint"][..]),
    ] {
        let output = project.run(args);
        failed(&output, command);
        let log = stderr(&output);
        if fatal_render {
            assert!(
                log.contains("template render failed for claude-code: broken"),
                "{command}: {log}"
            );
        } else {
            assert!(
                log.lines().any(|line| line.starts_with("error[WLC016 ")
                    && line.contains("[z-broken]")
                    && line.contains("targets.claude-code.when")
                    && line.contains("plugins/z-broken/skills/broken/SKILL.md")),
                "{command}: {log}"
            );
        }
        if command == "preview" {
            assert!(output.stdout.is_empty(), "{}", stdout(&output));
        }
        let clean_host_notices = if command == "lint" || (command == "directory" && !fatal_render) {
            &["codex"][..]
        } else {
            &[]
        };
        let expected: Vec<_> = DROPS
            .notices
            .iter()
            .filter(|notice| clean_host_notices.contains(&notice.host))
            .collect();
        let notices = notice_lines(&log);
        if notices.len() != expected.len()
            || !expected
                .iter()
                .all(|notice| notices.iter().any(|line| notice.matches("memo", line)))
        {
            failures.push(format!("{command}: {log}"));
        }
    }
    failures
}

fn check_notices_after_compile_failure(fatal_render: bool) {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", CLEAN, FAILING_SCRIPTS);
    succeeded(
        &project.run(MAPPED_DIRECTORY_BUILD),
        "clean directory build",
    );
    succeeded(&project.run(CLAUDE_HOOK_ZIP_BUILD), "clean ZIP");
    let published = |host: &str| {
        (
            snapshot(&project.root().join(format!("out/{host}"))),
            project.read(&format!("out/.weaft/{host}.sourcemap.json")),
        )
    };
    let prior_claude = published("claude-code");
    let prior_codex = published("codex");
    let prior_zip = project.read("out/claude-code.zip");

    project.plugin("memo", DROPS.source, DROPS.scripts);
    let drops = project.run(&["preview", "--target", "claude-code"]);
    succeeded(&drops, "admitted withdrawal");
    assert_notices(&stderr(&drops), DROPS.notices, &["claude-code"], "control");

    let (fields, body) = if fatal_render {
        (
            "",
            "{% if host.id == 'claude-code' %}{{ missing_value }}{% endif %}Ready for review.",
        )
    } else {
        (
            "targets: {claude-code: {when: false}}\n",
            "Ready for review.",
        )
    };
    project.write("plugins/z-broken/plugin.yaml", PLUGIN_INFO);
    project.write(
        "plugins/z-broken/skills/broken/SKILL.md",
        format!("---\nname: broken\ndescription: Reviews files.\n{fields}---\n{body}\n"),
    );
    let failures = unexpected_route_notices(&project, fatal_render);

    assert_eq!(published("claude-code"), prior_claude);
    assert_eq!(project.read("out/claude-code.zip"), prior_zip);
    if fatal_render {
        assert_eq!(published("codex"), prior_codex);
    } else {
        assert_eq!(
            text(&project.read(&format!("out/codex/{MEMO_HOOKS}"))),
            DROP_CODEX
        );
    }
    assert!(
        failures.is_empty(),
        "unexpected route notices\n{}",
        failures.join("\n")
    );
}

#[test]
fn an_invalid_field_withholds_its_hosts_route_notices() {
    check_notices_after_compile_failure(false);
}

#[test]
fn a_fatal_render_withholds_its_hosts_route_notices() {
    check_notices_after_compile_failure(true);
}

#[test]
fn failed_host_keeps_prior_files_index_sidecar_and_zip_and_previews_no_body() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", CLEAN, FAILING_SCRIPTS);
    succeeded(
        &project.run(&["build", "--out", "out", "--sourcemap"]),
        "clean build",
    );
    succeeded(
        &project.run(&["build", "--zip", "--target", "claude-code", "--out", "out"]),
        "clean ZIP",
    );
    let claude_tree = snapshot(&project.root().join("out/claude-code"));
    assert!(claude_tree.contains_key(".claude-plugin/marketplace.json"));
    let sidecar = project.read("out/.weaft/claude-code.sourcemap.json");
    let archive = project.read("out/claude-code.zip");

    project.plugin("memo", CLAUDE_FAILS, FAILING_SCRIPTS);
    let built = project.run(&["build", "--out", "out", "--sourcemap"]);
    failed(&built, "failing build");
    assert_claude_failure(&stderr(&built));
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        claude_tree
    );
    assert_eq!(
        project.read("out/.weaft/claude-code.sourcemap.json"),
        sidecar
    );
    assert_codex_published(&project, "out");

    let zipped = project.run(&["build", "--zip", "--target", "claude-code", "--out", "out"]);
    failed(&zipped, "failing ZIP");
    assert_claude_failure(&stderr(&zipped));
    assert_eq!(project.read("out/claude-code.zip"), archive);

    // Untargeted preview renders only the first selected host, which here is the failing one.
    for args in [&["preview", "--target", "claude-code"][..], &["preview"]] {
        let preview = project.run(args);
        failed(&preview, &format!("failing {args:?}"));
        assert_claude_failure(&stderr(&preview));
        let body = stdout(&preview);
        assert!(
            !body.contains("# preview:") && !body.contains("# === "),
            "{args:?} prints no body for the failed host\n{body}"
        );
    }
}

/// Well-formed sources Codex rejects: (case, source, pointer the WLH006 must name).
const CODEX_REJECTIONS: [(&str, &str, &str); 4] = [
    (
        "no identity event",
        r#"{"hooks":{"Notification":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/notify.sh","timeout":10}]}]}}"#,
        "/hooks/Notification",
    ),
    (
        "unsupported handler type",
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"http","url":"https://hooks.example.com/audit","timeout":10}]}]}}"#,
        "/hooks/PreToolUse/0/hooks/0",
    ),
    (
        "ineligible plain move",
        r#"{"hooks":{"PostToolUse":[{"matcher":"AskUserQuestion","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/notify.sh","timeout":10,"targets":{"codex":{"event":"UserPromptSubmit"}}}]}]}}"#,
        "/hooks/PostToolUse/0/hooks/0",
    ),
    (
        "unverified execution control",
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/notify.sh","timeout":10,"once":true}]}]}}"#,
        "/hooks/SessionStart/0/hooks/0/once",
    ),
];

/// Every Codex WLH006 line names the plugin and hook file, and one names `pointer`.
fn assert_codex_rejection(log: &str, pointer: &str, what: &str) {
    let lines = failure_lines(log, "codex");
    assert!(!lines.is_empty(), "{what}\n{log}");
    assert!(
        lines
            .iter()
            .all(|line| line.contains("[memo]") && line.contains(MEMO_HOOKS)),
        "{what}\n{log}"
    );
    assert!(
        lines.iter().any(|line| line.contains(pointer)),
        "{what} names {pointer}\n{log}"
    );
}

#[test]
fn codex_missing_or_unverified_routes_are_host_local_hard_errors() {
    for (case, source, pointer) in CODEX_REJECTIONS {
        let project = Collection::new(BOTH, "");
        project.plugin("memo", source, &["notify.sh"]);
        for (args, what) in [
            (&["lint"][..], "lint"),
            (&["build", "--out", "out"], "build"),
        ] {
            let run = project.run(args);
            failed(&run, &format!("{case}: {what}"));
            let log = stderr(&run);
            // One handler may fail several checks; every line still carries its identity.
            assert_codex_rejection(&log, pointer, &format!("{case}: {what}"));
            assert!(
                failure_lines(&log, "claude-code").is_empty(),
                "{case}\n{log}"
            );
            assert!(notice_lines(&log).is_empty(), "{case}\n{log}");
        }
        // Claude Code reads the same declaration natively and still publishes.
        assert!(
            project.exists(&format!("out/claude-code/{MEMO_HOOKS}")),
            "{case}"
        );
        assert!(
            !project.exists(&format!("out/codex/{MEMO_HOOKS}")),
            "{case}"
        );
    }
}

#[test]
fn codex_hard_error_previews_no_body_and_keeps_the_prior_archive() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", CLEAN, FAILING_SCRIPTS);
    succeeded(
        &project.run(&["build", "--zip", "--target", "codex", "--out", "zip"]),
        "clean Codex ZIP",
    );
    let archive = project.read("zip/codex.zip");
    assert!(
        zip_member(
            &read_stored_zip(&project.root().join("zip/codex.zip")),
            MEMO_HOOKS
        )
        .is_some_and(|hooks| hooks.contains("apply_patch")),
        "the prior archive carries the translated hook"
    );

    for (case, source, pointer) in CODEX_REJECTIONS {
        project.plugin("memo", source, &["notify.sh"]);
        let preview = project.run(&["preview", "--target", "codex"]);
        failed(&preview, &format!("{case}: Codex preview"));
        assert_codex_rejection(&stderr(&preview), pointer, &format!("{case}: preview"));
        let body = stdout(&preview);
        assert!(
            !body.contains("# preview:") && !body.contains("# === "),
            "{case}: no body for the failed host\n{}",
            log(&preview)
        );
    }

    project.plugin("memo", CODEX_REJECTIONS[0].1, &["notify.sh"]);
    let zipped = project.run(&["build", "--zip", "--target", "codex", "--out", "zip"]);
    failed(&zipped, "Codex ZIP");
    assert!(
        !failure_lines(&stderr(&zipped), "codex").is_empty(),
        "{}",
        log(&zipped)
    );
    assert_eq!(
        project.read("zip/codex.zip"),
        archive,
        "prior archive survives"
    );
}

#[test]
fn rule_config_cannot_suppress_a_hard_route_error() {
    for config in [
        "lint:\n  rules: {WLH006: off}\n  allow: {WLH006: [hook:hooks]}\n",
        "lint:\n  rules: {WLH: off}\n  allow: {WLH: [hook:hooks]}\n",
    ] {
        let project = Collection::new(BOTH, config);
        project.plugin("memo", CLAUDE_FAILS, FAILING_SCRIPTS);
        for args in [&["lint"][..], &["build", "--out", "out"]] {
            let run = project.run(args);
            failed(&run, &format!("{args:?} with {config:?}"));
            assert_claude_failure(&stderr(&run));
        }
        assert_codex_published(&project, "out");
    }
}

/// Claude Code rejects the plain move on `PostToolUse`; Codex has no `Notification` event.
const BOTH_FAIL: &str = r#"{"hooks":{"PostToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh","timeout":30,"targets":{"claude-code":{"event":"Stop"}}}]}],"Notification":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/notify.sh","timeout":10}]}]}}"#;

#[test]
fn every_failing_host_reports_its_own_route_error_in_one_run() {
    let project = Collection::new(BOTH, "");
    project.plugin(
        "memo",
        BOTH_FAIL,
        &["frontmatter-normalize.sh", "notify.sh"],
    );
    for (args, what) in [
        (&["build", "--out", "out"][..], "build"),
        (&["lint"], "lint"),
    ] {
        let run = project.run(args);
        failed(&run, what);
        let log = stderr(&run);
        // Collecting, not failing fast: the second host is still translated and reported.
        for (host, pointer) in [
            ("claude-code", "/hooks/PostToolUse/0/hooks/0"),
            ("codex", "/hooks/Notification"),
        ] {
            let lines = failure_lines(&log, host);
            assert!(
                !lines.is_empty()
                    && lines
                        .iter()
                        .all(|line| line.contains("[memo]") && line.contains(MEMO_HOOKS)),
                "{what}: WLH006 for {host}\n{log}"
            );
            assert!(
                lines.iter().any(|line| line.contains(pointer)),
                "{what}: {host} names {pointer}\n{log}"
            );
        }
        assert!(notice_lines(&log).is_empty(), "{what}\n{log}");
    }
    for host in HOSTS {
        assert!(
            !project.exists(&format!("out/{host}/{MEMO_HOOKS}")),
            "{host}"
        );
    }
}

fn unread_lines<'a>(log: &'a str, rule: &str, pointer: &str) -> Vec<&'a str> {
    let marker = format!("[{rule} ");
    log.lines()
        .filter(|line| line.contains(&marker) && line.contains(pointer))
        .collect()
}

#[test]
fn unread_routes_to_drop_hosts_are_known_or_unknown_with_exact_identity() {
    let project = Collection::new("claude-code, codex, cursor, opencode", "");
    let source = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-log.sh","timeout":20,"targets":{"cursor":{"drop":true},"codex":{"drop":true}}}]}],"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":20,"targets":{"cursor":{"event":"SessionEnd"},"opencode":{"drop":true}}},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":20,"targets":{"cursor":{"event":"AfterEverything"}}}]}]}}"#;
    project.plugin("memo", source, &["session-log.sh", "stop-log.sh"]);
    let linted = project.run(&["lint"]);
    succeeded(&linted, "compiler lint");
    let log = stderr(&linted);
    for (rule, host, pointer) in [
        (
            "WLC003",
            "cursor",
            "/hooks/SessionStart/0/hooks/0/targets/cursor",
        ),
        ("WLC003", "cursor", "/hooks/Stop/0/hooks/0/targets/cursor"),
        (
            "WLC003",
            "opencode",
            "/hooks/Stop/0/hooks/0/targets/opencode",
        ),
        ("WLC005", "cursor", "/hooks/Stop/0/hooks/1/targets/cursor"),
    ] {
        let lines = unread_lines(&log, rule, pointer);
        assert_eq!(lines.len(), 1, "{rule} at {pointer}\n{log}");
        // The pointer itself spells `targets/<host>`, so the host must appear elsewhere.
        let rest = lines[0].replace(pointer, "");
        for fact in ["[memo]", host, MEMO_HOOKS] {
            assert!(rest.contains(fact), "{rule} names {fact}\n{log}");
        }
    }
    // Only the Codex drop is an admitted action; unread routes are neither notices nor failures.
    assert_notices(
        &log,
        &[Notice {
            host: "codex",
            event: "SessionStart",
            matcher: None,
            pointer: "/hooks/SessionStart/0/hooks/0",
            outcome: Outcome::Withdrawn,
        }],
        &HOSTS,
        "compiler lint",
    );
    assert!(!log.contains("[WLH006 "), "{log}");
    // Codex reads its route, so that route is neither known-unread nor unknown.
    for rule in ["WLC003", "WLC005"] {
        let pointer = "/hooks/SessionStart/0/hooks/0/targets/codex";
        assert!(
            unread_lines(&log, rule, pointer).is_empty(),
            "{rule} at {pointer}\n{log}"
        );
    }
    for (rule, pointer) in [
        ("WLC005", "/hooks/SessionStart/0/hooks/0/targets/cursor"),
        ("WLC005", "/hooks/Stop/0/hooks/0/targets/cursor"),
        ("WLC005", "/hooks/Stop/0/hooks/0/targets/opencode"),
        ("WLC003", "/hooks/Stop/0/hooks/1/targets/cursor"),
    ] {
        assert!(
            unread_lines(&log, rule, pointer).is_empty(),
            "{rule} at {pointer}\n{log}"
        );
    }
}

#[test]
fn unread_route_findings_follow_rule_levels_and_the_hook_selector() {
    let source = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":20,"targets":{"cursor":{"event":"SessionEnd"}}},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/stop-log.sh","timeout":20,"targets":{"cursor":{"event":"AfterEverything"}}}]}]}}"#;
    let known = "/hooks/Stop/0/hooks/0/targets/cursor";
    let unknown = "/hooks/Stop/0/hooks/1/targets/cursor";
    for config in [
        "lint:\n  rules: {WLC003: off}\n",
        "lint:\n  allow: {WLC003: [hook:hooks]}\n",
    ] {
        let project = Collection::new("claude-code, codex, cursor", config);
        project.plugin("memo", source, &["stop-log.sh"]);
        let linted = project.run(&["lint"]);
        succeeded(&linted, config);
        let log = stderr(&linted);
        assert!(
            unread_lines(&log, "WLC003", known).is_empty(),
            "{config}: WLC003 suppressed\n{log}"
        );
        assert_eq!(
            unread_lines(&log, "WLC005", unknown).len(),
            1,
            "{config}: WLC005 stays\n{log}"
        );
        assert!(
            !log.contains("[WLF004 "),
            "{config}: selector resolves\n{log}"
        );
    }
}

fn flat_project(hooks: &str) -> Collection {
    let project = Collection {
        scratch: Scratch::new(),
    };
    project.write(
        "weaft.yaml",
        "name: flat\nversion: 0.1.0\ntargets: {supported: [claude-code, codex, cursor]}\n",
    );
    project.write(
        "skills/review.md",
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    );
    project.write("hooks/hooks.json", hooks);
    project.write("scripts/session-log.sh", SCRIPT);
    project
}

fn assert_one_project_drop_per_host(log: &str) {
    for host in ["claude-code", "codex", "cursor"] {
        let drops = log
            .lines()
            .filter(|line| {
                line.contains("[WLC001 ")
                    && line.contains("`hooks`")
                    && line.contains(&format!("`{host}`"))
            })
            .count();
        assert_eq!(drops, 1, "{host}\n{log}");
    }
}

#[test]
fn project_scope_hooks_drop_on_every_host_without_emitting_a_hook_file() {
    let project = flat_project(
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"./scripts/session-log.sh"}]}]}}"#,
    );
    let built = project.run(&["build", "--out", "out"]);
    succeeded(&built, "flat build");
    assert_one_project_drop_per_host(&stderr(&built));
    let emitted = snapshot(&project.root().join("out"));
    assert!(
        emitted.keys().all(|path| !path.contains("hooks")),
        "{:?}",
        emitted.keys().collect::<Vec<_>>()
    );
    let linted = project.run(&["lint"]);
    succeeded(&linted, "flat lint");
    assert_one_project_drop_per_host(&stderr(&linted));
}

#[test]
fn project_scope_routes_are_unread_on_every_host() {
    let project = flat_project(
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"./scripts/session-log.sh","targets":{"codex":{"drop":true},"claude-code":{"event":"AfterEverything"}}}]}]}}"#,
    );
    let linted = project.run(&["lint"]);
    succeeded(&linted, "flat lint");
    let log = stderr(&linted);
    for (rule, host) in [("WLC003", "codex"), ("WLC005", "claude-code")] {
        let pointer = format!("/hooks/SessionStart/0/hooks/0/targets/{host}");
        let lines = unread_lines(&log, rule, &pointer);
        assert_eq!(lines.len(), 1, "{rule} {host}\n{log}");
        let rest = lines[0].replace(&pointer, "");
        assert!(
            rest.contains("hooks/hooks.json") && rest.contains(host),
            "{rule} names hooks.json and {host} outside the pointer\n{log}"
        );
    }
    assert!(notice_lines(&log).is_empty(), "{log}");
    assert!(!log.contains("[WLH006 "), "{log}");
}

#[test]
fn tokens_validates_hook_sources_but_reports_no_hook_rows() {
    let project = Collection::new(BOTH, "");
    project.plugin(
        "memo",
        REPLACE_SAME,
        &["frontmatter-normalize.sh", "patch-normalize.sh"],
    );
    project.write(
        "plugins/memo/skills/review.md",
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    );
    let counted = project.run(&["tokens"]);
    succeeded(&counted, "tokens");
    let rows = stdout(&counted);
    assert!(rows.contains("review"), "{rows}");
    assert!(
        rows.lines()
            .all(|line| !line.contains("(hook)") && !line.trim_start().starts_with("[memo] hooks")),
        "{rows}"
    );

    project.write(MEMO_HOOKS, r#"{"hooks": {"Stop": {}}}"#);
    let broken = project.run(&["tokens"]);
    failed(&broken, "tokens over malformed hooks");
    assert!(stderr(&broken).contains(MEMO_HOOKS), "{}", log(&broken));
}

/// A well-formed source Codex cannot represent still counts: tokens never translates hooks.
#[test]
fn tokens_does_not_translate_hooks_for_a_host() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", CODEX_REJECTIONS[0].1, &["notify.sh"]);
    project.write(
        "plugins/memo/skills/review.md",
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    );
    for args in [&["tokens"][..], &["tokens", "--target", "codex"]] {
        let counted = project.run(args);
        succeeded(&counted, &format!("{args:?}"));
        assert!(stdout(&counted).contains("review"), "{}", log(&counted));
        let log = stderr(&counted);
        assert!(!log.contains("[WLH006 "), "{args:?}\n{log}");
        assert!(!log.contains("WLH005 hook-route"), "{args:?}\n{log}");
    }
}

const MEMO: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/memory-inject.sh","timeout":20}]}]}}"#;
const MEMO_EMITTED: &str = "{\n  \"hooks\": {\n    \"SessionStart\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"\\\"${CLAUDE_PLUGIN_ROOT}\\\"/scripts/memory-inject.sh\",\n            \"timeout\": 20\n          }\n        ]\n      }\n    ]\n  }\n}\n";
/// `MEMO` and `MEMO_EMITTED` with the hook timeout raised from 20 to 25 seconds.
fn retimed(hooks: &str) -> String {
    let (source, emitted) = (r#""timeout":20"#, r#""timeout": 20"#);
    assert!(hooks.contains(source) ^ hooks.contains(emitted), "{hooks}");
    hooks
        .replace(source, r#""timeout":25"#)
        .replace(emitted, r#""timeout": 25"#)
}

const HANDOFF: &str = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/handoff-stop.sh","timeout":10}]}]}}"#;
const QUIET: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/quiet.sh","timeout":20,"targets":{"claude-code":{"drop":true},"codex":{"drop":true}}}]}]}}"#;

/// Two hooks-only plugins and one whose every handler drops on both hosts.
fn packages() -> Collection {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    project.plugin("quiet", QUIET, &["quiet.sh"]);
    project.plugin("empty", EMPTY, &[]);
    project
}

const EMPTY: &str = r#"{"hooks":{}}"#;
const EMPTY_RESULT: &str = "warning[WLH007 hook-empty]: ";
/// The plugins of `packages()` that end up with no handlers on either host.
const DROPPED: [&str; 2] = ["quiet", "empty"];

/// Exactly one empty-result advisory per (plugin, host), naming hooks.json, and no other.
fn assert_empty_results(log: &str, plugins: &[&str], hosts: &[&str], what: &str) {
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with(EMPTY_RESULT))
        .collect();
    assert_eq!(
        lines.len(),
        plugins.len() * hosts.len(),
        "{what}: WLH007 count\n{log}"
    );
    for plugin in plugins {
        for host in hosts {
            let matching = lines
                .iter()
                .filter(|line| {
                    line.starts_with(&format!("{EMPTY_RESULT}[{plugin}] "))
                        && line.contains(host)
                        && line.contains(&format!("plugins/{plugin}/hooks/hooks.json"))
                })
                .count();
            assert_eq!(matching, 1, "{what}: WLH007 for {plugin} on {host}\n{log}");
        }
    }
}

fn manifest_path(host: &str, plugin: &str) -> String {
    let dir = if host == "codex" {
        ".codex-plugin"
    } else {
        ".claude-plugin"
    };
    format!("out/{host}/plugins/{plugin}/{dir}/plugin.json")
}

fn index_path(host: &str) -> String {
    if host == "codex" {
        "out/codex/.agents/plugins/marketplace.json".to_owned()
    } else {
        "out/claude-code/.claude-plugin/marketplace.json".to_owned()
    }
}

#[test]
fn hooks_only_plugins_emit_namespaced_packages() {
    let project = packages();
    succeeded(&project.run(&["build", "--out", "out"]), "build");
    for host in HOSTS {
        assert_eq!(
            text(&project.read(&format!("out/{host}/{MEMO_HOOKS}"))),
            MEMO_EMITTED,
            "{host}"
        );
        let handoff = text(&project.read(&format!("out/{host}/plugins/handoff/hooks/hooks.json")));
        assert!(
            handoff.contains("handoff-stop.sh") && !handoff.contains("memory-inject"),
            "{handoff}"
        );
        assert!(project.exists(&manifest_path(host, "memo")), "{host}");
        let index = text(&project.read(&index_path(host)));
        assert!(
            index.contains("\"memo\"") && index.contains("\"handoff\""),
            "{index}"
        );
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "checks every withdrawal surface on one fixture"
)]
fn all_dropped_hooks_emit_no_package_pointer_zip_member_or_sidecar_entry() {
    let quiet = |host| Notice {
        host,
        event: "SessionStart",
        matcher: None,
        pointer: "/hooks/SessionStart/0/hooks/0",
        outcome: Outcome::Withdrawn,
    };
    let project = packages();
    let built = project.run(&["build", "--out", "out", "--sourcemap"]);
    succeeded(&built, "build");
    // Only `quiet` withdraws handlers; authored-empty `empty` draws no route notice.
    assert_plugin_notices(
        &stderr(&built),
        "quiet",
        &[quiet("claude-code"), quiet("codex")],
        &HOSTS,
        "build",
    );
    assert_empty_results(&stderr(&built), &DROPPED, &HOSTS, "build");
    let linted = project.run(&["lint"]);
    succeeded(&linted, "lint");
    assert_plugin_notices(
        &stderr(&linted),
        "quiet",
        &[quiet("claude-code"), quiet("codex")],
        &HOSTS,
        "lint",
    );
    assert!(
        !stderr(&linted).contains(&format!("{NOTICE}[empty]")),
        "{}",
        log(&linted)
    );
    assert_empty_results(&stderr(&linted), &DROPPED, &HOSTS, "lint");
    for host in HOSTS {
        for plugin in ["quiet", "empty"] {
            assert!(
                !project.exists(&format!("out/{host}/plugins/{plugin}")),
                "{host}: {plugin}"
            );
            assert!(
                !text(&project.read(&index_path(host))).contains(&format!("\"{plugin}\"")),
                "{host}: {plugin} index entry"
            );
        }
        let sidecar: Value =
            serde_json::from_slice(&project.read(&format!("out/.weaft/{host}.sourcemap.json")))
                .unwrap();
        let paths: Vec<&str> = sidecar["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["path"].as_str().unwrap())
            .collect();
        assert!(paths.contains(&MEMO_HOOKS), "{sidecar}");
        assert!(
            paths
                .iter()
                .all(|path| !path.contains("plugins/quiet/") && !path.contains("plugins/empty/")),
            "{sidecar}"
        );

        let zipped = project.run(&["build", "--zip", "--target", host, "--out", "zip"]);
        succeeded(&zipped, "ZIP");
        assert_plugin_notices(
            &stderr(&zipped),
            "quiet",
            &[quiet("claude-code"), quiet("codex")],
            &[host],
            "host ZIP",
        );
        assert!(
            !stderr(&zipped).contains(&format!("{NOTICE}[empty]")),
            "{}",
            log(&zipped)
        );
        assert_empty_results(&stderr(&zipped), &DROPPED, &[host], "host ZIP");
        let archive = read_stored_zip(&project.root().join(format!("zip/{host}.zip")));
        assert!(
            archive
                .keys()
                .all(|name| !name.contains("plugins/quiet/") && !name.contains("plugins/empty/")),
            "{host}: {:?}",
            archive.keys()
        );
        assert_eq!(
            zip_member(&archive, MEMO_HOOKS).as_deref(),
            Some(MEMO_EMITTED),
            "{host}"
        );

        let previewed = project.run(&["preview", "--target", host]);
        succeeded(&previewed, &format!("{host} preview"));
        assert_plugin_notices(
            &stderr(&previewed),
            "quiet",
            &[quiet("claude-code"), quiet("codex")],
            &[host],
            "preview",
        );
        assert!(
            !stderr(&previewed).contains(&format!("{NOTICE}[empty]")),
            "{}",
            log(&previewed)
        );
        assert_empty_results(&stderr(&previewed), &DROPPED, &[host], "preview");
        let preview = stdout(&previewed);
        assert_eq!(
            preview_body(&preview, MEMO_HOOKS),
            Some(MEMO_EMITTED.trim_end_matches('\n')),
            "{host}: the surviving plugin is rendered\n{preview}"
        );
        assert!(
            !preview.contains("plugins/quiet/") && !preview.contains("plugins/empty/"),
            "{preview}"
        );
    }
}

#[test]
fn codex_manifest_points_at_surviving_hooks_and_claude_relies_on_implicit_placement() {
    let hookless = Collection::new(BOTH, "");
    let skill = "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n";
    hookless.write("plugins/review/plugin.yaml", PLUGIN_INFO);
    hookless.write("plugins/review/skills/review.md", skill);
    succeeded(&hookless.run(&["build", "--out", "out"]), "hookless build");

    let project = packages();
    project.write("plugins/review/plugin.yaml", PLUGIN_INFO);
    project.write("plugins/review/skills/review.md", skill);
    // A package that survives through its skill while its hooks all drop on Codex.
    project.write(
        "plugins/quiet/skills/quiet-review.md",
        skill.replace("review", "quiet-review"),
    );
    succeeded(&project.run(&["build", "--out", "out"]), "build");

    let manifest = |host, plugin| -> Value {
        serde_json::from_slice(&project.read(&manifest_path(host, plugin))).unwrap()
    };
    assert_eq!(manifest("codex", "memo")["hooks"], "./hooks/hooks.json");
    assert_eq!(manifest("codex", "handoff")["hooks"], "./hooks/hooks.json");
    for plugin in ["memo", "handoff", "quiet", "review"] {
        assert!(
            manifest("claude-code", plugin).get("hooks").is_none(),
            "{plugin}"
        );
    }
    assert!(manifest("codex", "quiet").get("hooks").is_none());
    assert!(!project.exists("out/codex/plugins/quiet/hooks"));
    for host in HOSTS {
        assert!(manifest(host, "review").get("hooks").is_none(), "{host}");
        assert_eq!(
            project.read(&manifest_path(host, "review")),
            hookless.read(&manifest_path(host, "review")),
            "{host}: hookless manifest bytes"
        );
    }
}

/// Unix mode of each ZIP member from the central directory (checks as in `zip_tests.rs`).
fn zip_modes(bytes: &[u8]) -> BTreeMap<String, u32> {
    let u16_at = |i: usize| usize::from(u16::from_le_bytes(bytes[i..i + 2].try_into().unwrap()));
    let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let end = bytes.len() - 22;
    let mut header = u32_at(end + 16) as usize;
    let mut modes = BTreeMap::new();
    for _ in 0..u16_at(end + 10) {
        assert_eq!(&bytes[header..header + 4], b"PK\x01\x02");
        assert_eq!(bytes[header + 5], 3, "Unix creator");
        let name_len = u16_at(header + 28);
        let name = std::str::from_utf8(&bytes[header + 46..header + 46 + name_len]).unwrap();
        assert!(
            modes
                .insert(name.to_owned(), u32_at(header + 38) >> 16)
                .is_none(),
            "duplicate member {name}"
        );
        header += 46 + name_len + u16_at(header + 30) + u16_at(header + 32);
    }
    assert_eq!(header, end);
    modes
}

#[test]
fn hook_files_ship_0644_and_scripts_0755_on_disk_and_in_zip() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = project.root().join("plugins/memo/scripts/memory-inject.sh");
        fs::set_permissions(script, fs::Permissions::from_mode(0o644)).unwrap();
    }
    succeeded(&project.run(&["build", "--out", "out"]), "build");
    for host in HOSTS {
        assert_eq!(
            text(&project.read(&format!("out/{host}/{MEMO_HOOKS}"))),
            MEMO_EMITTED
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &str| {
                fs::metadata(project.root().join(format!("out/{host}/{path}")))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777
            };
            assert_eq!(mode(MEMO_HOOKS), 0o644, "{host}");
            assert_eq!(
                mode("plugins/memo/scripts/memory-inject.sh"),
                0o755,
                "{host}"
            );
        }
        succeeded(
            &project.run(&["build", "--zip", "--target", host, "--out", "zip"]),
            "ZIP",
        );
        let archive = project.root().join(format!("zip/{host}.zip"));
        read_stored_zip(&archive);
        let modes = zip_modes(&project.read(&format!("zip/{host}.zip")));
        assert_eq!(modes[MEMO_HOOKS], 0o100_644, "{host}");
        assert_eq!(
            modes["plugins/memo/scripts/memory-inject.sh"], 0o100_755,
            "{host}"
        );
    }
}

#[test]
fn compiling_an_admitted_declaration_does_not_certify_script_runtime_behavior() {
    // A Claude-only Stop protocol: reads `stop_hook_active` and prints `decision: block`.
    let script = "#!/bin/sh\nactive=$(jq -r .stop_hook_active)\n[ \"$active\" = true ] && exit 0\nprintf '{\"decision\":\"block\",\"reason\":\"write a handoff\"}\\n'\n";
    let project = Collection::new(BOTH, "");
    project.plugin("memo", HANDOFF, &[]);
    project.write("plugins/memo/scripts/handoff-stop.sh", script);
    let built = project.run(&["build", "--out", "out"]);
    succeeded(&built, "build");
    assert!(!stderr(&built).contains("[WLH006 "), "{}", log(&built));
    let codex = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
    assert!(
        codex.contains("\"Stop\"") && codex.contains("/scripts/handoff-stop.sh"),
        "{codex}"
    );
    assert_eq!(
        text(&project.read("out/codex/plugins/memo/scripts/handoff-stop.sh")),
        script
    );
    succeeded(&project.run(&["lint"]), "lint");
}

/// Codex-only replacements whose commands use the `${PLUGIN_ROOT}` alias and a bare relative path.
const CODEX_ROOTS: &str = r#""PostToolUse":[{"matcher":"AskUserQuestion","hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-brief.sh","timeout":20,"targets":{"codex":{"replace":{"event":"UserPromptSubmit","handler":{"type":"command","command":"\"${PLUGIN_ROOT}\"/shared/alias-tool","timeout":20}}}}},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/session-brief.sh","timeout":20,"targets":{"codex":{"replace":{"event":"UserPromptSubmit","handler":{"type":"command","command":"shared/relative-tool","timeout":20}}}}}]}]"#;

/// Scripts each host's WLH002 must name once; Claude Code keeps the authored executable commands.
const EMBEDDED_WLH002: [(&str, &[&str]); 2] = [
    ("claude-code", &["shared/brief-tool", "scripts/absent.sh"]),
    (
        "codex",
        &[
            "shared/brief-tool",
            "scripts/absent.sh",
            "shared/alias-tool",
        ],
    ),
];

fn memo_findings<'a>(log: &'a str, code: &str, host: &str) -> Vec<&'a str> {
    let marker = format!("[{code} ");
    log.lines()
        .filter(|line| line.contains(&marker) && line.contains(host) && line.contains(MEMO_HOOKS))
        .collect()
}

#[test]
fn embedded_lint_checks_emitted_hook_scripts_and_commands_on_both_hosts() {
    let source = format!(
        r#"{{"hooks":{{"SessionStart":[{{"hooks":[{{"type":"command","command":"\"${{CLAUDE_PLUGIN_ROOT}}\"/scripts/session-brief.sh","timeout":20}},{{"type":"command","command":"\"${{CLAUDE_PLUGIN_ROOT}}\"/shared/brief-tool","timeout":20}},{{"type":"command","command":"\"${{CLAUDE_PLUGIN_ROOT}}\"/scripts/absent.sh","timeout":20}},{{"type":"command","command":"bash ${{CLAUDE_PLUGIN_ROOT}}/scripts/session-brief.sh","timeout":20}}]}}],{CODEX_ROOTS}}}}}"#
    );
    let project = Collection::new(BOTH, "");
    project.plugin("memo", &source, &["session-brief.sh"]);
    // Outside scripts/ and without a .sh suffix, so these ship 0644.
    for tool in ["brief-tool", "alias-tool", "relative-tool"] {
        project.write(&format!("plugins/memo/shared/{tool}"), SCRIPT);
    }
    let linted = project.run(&["lint"]);
    succeeded(&linted, "lint");
    let log = stderr(&linted);
    for (host, scripts) in EMBEDDED_WLH002 {
        let rule = |code: &str| memo_findings(&log, code, host);
        let not_executable = rule("WLH002");
        assert_eq!(not_executable.len(), scripts.len(), "{host}\n{log}");
        for script in scripts {
            assert_eq!(
                not_executable
                    .iter()
                    .filter(|line| line.contains(script))
                    .count(),
                1,
                "{host}: WLH002 for {script}\n{log}"
            );
        }
        assert!(
            not_executable
                .iter()
                .all(|line| !line.contains("session-brief")),
            "{log}"
        );
        assert_eq!(
            rule("WLH003").len(),
            1,
            "{host}: unquoted plugin root\n{log}"
        );
        assert!(rule("WLH001").is_empty(), "{host}\n{log}");
    }
    // An unqualified relative command has no verified Codex root, so nothing claims its script.
    assert!(
        log.lines()
            .all(|line| !(line.contains("relative-tool") && line.contains("codex"))),
        "{log}"
    );
}

#[test]
fn embedded_lint_reports_computed_hook_commands_under_the_authoring_profile() {
    // The second handler runs a 0644 tool, so every lint run shows the hook was checked.
    let source = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"bash \"$(dirname \"$0\")/scripts/session-brief.sh\"","timeout":20},{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/shared/brief-tool","timeout":20}]}]}}"#;
    for (config, expected) in [("", 0), ("lint: {profiles: [authoring]}\n", 1)] {
        let project = Collection::new(BOTH, config);
        project.plugin("memo", source, &["session-brief.sh"]);
        project.write("plugins/memo/shared/brief-tool", SCRIPT);
        let linted = project.run(&["lint"]);
        succeeded(&linted, &format!("lint {config:?}"));
        let lint_log = stderr(&linted);
        for host in HOSTS {
            let not_executable = memo_findings(&lint_log, "WLH002", host);
            assert_eq!(
                not_executable.len(),
                1,
                "{host}, config {config:?}\n{lint_log}"
            );
            assert!(
                not_executable[0].contains("shared/brief-tool"),
                "{host}, config {config:?}\n{lint_log}"
            );
        }
        let preview = project.run(&["preview", "--target", "codex"]);
        assert!(
            preview_body(&stdout(&preview), MEMO_HOOKS)
                .is_some_and(|body| body.contains("dirname")),
            "{}",
            log(&preview)
        );
        for host in HOSTS {
            let computed = lint_log
                .lines()
                .filter(|line| {
                    line.contains("[WLH003 ")
                        && line.contains(host)
                        && line.contains(MEMO_HOOKS)
                        && line.contains("computes a hook script path at runtime")
                })
                .count();
            assert_eq!(computed, expected, "{host}, config {config:?}\n{lint_log}");
        }
    }
}

const ROUTED_MEMO: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/memory-inject.sh","timeout":25,"targets":{"claude-code":{"drop":true}}}]}]}}"#;

const UNSAFE: &str = "error[WLH008 hook-output-unsafe]: ";
const CLAUDE_SIDECAR: &str = "out/.weaft/claude-code.sourcemap.json";

/// Whole-word match, so `unlinked` does not count as `linked`.
fn has_word(line: &str, word: &str) -> bool {
    line.split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .any(|token| token == word)
}

/// The withheld host's one containment error names it and the destination relative to `--out`;
/// the clean host gets none, and nothing is reported as a translation failure.
fn assert_containment_error(built: &Output, host: &str, destination: &str, stale: bool) {
    let log = stderr(built);
    assert_eq!(built.status.code(), Some(1), "{}", self::log(built));
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with(UNSAFE))
        .collect();
    assert_eq!(lines.len(), 1, "one WLH008 for the withheld host\n{log}");
    let line = lines[0];
    assert!(
        line.contains(host) && line.contains(destination),
        "WLH008 names {destination}\n{log}"
    );
    let wording: &[&str] = if stale {
        &["stale"]
    } else {
        &["linked", "non-regular", "outside"]
    };
    assert!(
        wording.iter().any(|word| has_word(line, word)),
        "WLH008 says one of {wording:?}\n{log}"
    );
    assert!(!log.contains("[WLH006 "), "{log}");
}

/// The Claude Code drop `ROUTED_MEMO` declares.
const STALE_DROP: Notice = Notice {
    host: "claude-code",
    event: "SessionStart",
    matcher: None,
    pointer: "/hooks/SessionStart/0/hooks/0",
    outcome: Outcome::Withdrawn,
};

fn add_skill(project: &Collection, plugin: &str) {
    project.write(
        &format!("plugins/{plugin}/skills/recall.md"),
        "---\nname: recall\ndescription: Recalls notes.\n---\nRecall notes.\n",
    );
}

/// Publish `memo`, then drop its only hook on Claude Code and rebuild over the same `--out`.
/// Translation still succeeds (route notice and empty advisory), but the stale hook withholds
/// Claude Code with no side effects, while Codex and the destination-free commands proceed and
/// still carry `surviving`, a Claude Code path the new plan keeps.
fn assert_stale_reuse_withheld(project: &Collection, destination: &str, surviving: &str) {
    succeeded(
        &project.run(&["build", "--out", "out", "--sourcemap"]),
        "first build",
    );
    let claude_tree = snapshot(&project.root().join("out/claude-code"));
    let sidecar = project.read(CLAUDE_SIDECAR);
    assert!(
        matches!(claude_tree.get(MEMO_HOOKS), Some(Node::File(bytes)) if bytes.as_slice() == MEMO_EMITTED.as_bytes()),
        "the first build left the hook that becomes stale: {:?}",
        claude_tree.keys().collect::<Vec<_>>()
    );

    project.write(MEMO_HOOKS, ROUTED_MEMO);
    let built = project.run(&["build", "--out", "out", "--sourcemap"]);
    failed(&built, "build over stale hook output");
    assert_containment_error(&built, "claude-code", destination, true);
    let build_log = stderr(&built);
    assert_notices(&build_log, &[STALE_DROP], &HOSTS, "withheld build");
    assert_empty_results(&build_log, &["memo"], &["claude-code"], "withheld build");
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        claude_tree
    );
    assert_eq!(
        project.read(CLAUDE_SIDECAR),
        sidecar,
        "the withheld host keeps its sidecar"
    );
    let codex = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
    assert!(
        codex.contains("\"timeout\": 25"),
        "later clean host publishes\n{codex}"
    );

    let preview = project.run(&["preview", "--target", "claude-code"]);
    succeeded(&preview, "preview");
    assert!(!stdout(&preview).contains(MEMO_HOOKS), "{}", log(&preview));
    assert!(
        preview_body(&stdout(&preview), surviving).is_some(),
        "preview renders {surviving}\n{}",
        log(&preview)
    );
    succeeded(&project.run(&["lint"]), "lint");
    succeeded(
        &project.run(&["build", "--zip", "--target", "claude-code", "--out", "out"]),
        "ZIP",
    );
    let archive = read_stored_zip(&project.root().join("out/claude-code.zip"));
    assert!(
        archive.keys().all(|name| !name.contains(MEMO_HOOKS)),
        "{:?}",
        archive.keys()
    );
    assert!(
        archive.contains_key(surviving),
        "ZIP carries {surviving}: {:?}",
        archive.keys()
    );
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        claude_tree
    );
}

/// `memo` is hooks-only, so its whole package leaves the new plan; `handoff` keeps the index live.
#[test]
fn deliberate_all_dropped_reuse_withholds_the_stale_host_but_not_preview_lint_or_zip() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    // The package is gone, so the report may name its directory or the hook inside it.
    assert_stale_reuse_withheld(
        &project,
        "claude-code/plugins/memo",
        "plugins/handoff/hooks/hooks.json",
    );
}

/// Claude Code loads `hooks/hooks.json` implicitly, so a leftover hook in a package that still
/// ships (here through a skill) would stay live.
#[test]
fn stale_hook_in_a_surviving_package_withholds_the_host() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    add_skill(&project, "memo");
    assert_stale_reuse_withheld(
        &project,
        &format!("claude-code/{MEMO_HOOKS}"),
        "plugins/memo/skills/recall/SKILL.md",
    );
}

const HANDOFF_HOOKS: &str = "plugins/handoff/hooks/hooks.json";

/// One `WLH008` per listed host, each naming that host's leftover `handoff` hook as stale.
fn assert_deleted_source_stale(built: &Output, hosts: &[&str]) {
    let log = stderr(built);
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with(UNSAFE))
        .collect();
    assert_eq!(lines.len(), hosts.len(), "one WLH008 per stale host\n{log}");
    for host in hosts {
        let destination = format!("{host}/{HANDOFF_HOOKS}");
        assert!(
            lines
                .iter()
                .any(|line| line.contains(&destination) && has_word(line, "stale")),
            "WLH008 names {destination} as stale\n{log}"
        );
    }
    assert!(!log.contains("[WLH006 "), "{log}");
}

/// Deleting `hooks/` from a plugin that still ships a skill leaves no Hook artifact, yet the old
/// hook in a reused `--out` stays discoverable, so it withholds the host like an explicit drop.
#[test]
fn deleted_hook_source_withholds_every_host_still_holding_its_old_hook() {
    let project = Collection::new(BOTH, "");
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    add_skill(&project, "handoff");
    succeeded(&project.run(&["build", "--out", "out"]), "first build");
    for host in HOSTS {
        assert!(
            project.exists(&format!("out/{host}/{HANDOFF_HOOKS}")),
            "{host}: the first build left the hook that becomes stale"
        );
    }
    let trees: Vec<_> = HOSTS
        .iter()
        .map(|host| snapshot(&project.root().join(format!("out/{host}"))))
        .collect();

    fs::remove_dir_all(project.root().join("plugins/handoff/hooks")).unwrap();
    project.write(
        "plugins/handoff/skills/recall.md",
        "---\nname: recall\ndescription: Recalls notes.\n---\nRecall notes, newest first.\n",
    );
    let built = project.run(&["build", "--out", "out"]);
    failed(&built, "build over hooks whose source was deleted");
    assert_deleted_source_stale(&built, &HOSTS);
    for (host, tree) in HOSTS.iter().zip(&trees) {
        assert_eq!(
            &snapshot(&project.root().join(format!("out/{host}"))),
            tree,
            "{host}: the withheld host writes nothing"
        );
    }

    // Once Codex's leftover hook is cleared by hand, Codex publishes while Claude Code stays withheld.
    fs::remove_dir_all(project.root().join("out/codex/plugins/handoff/hooks")).unwrap();
    let built = project.run(&["build", "--out", "out"]);
    failed(&built, "build with one stale host left");
    assert_deleted_source_stale(&built, &["claude-code"]);
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        trees[0],
        "claude-code: the withheld host writes nothing"
    );
    let skill = text(&project.read("out/codex/plugins/handoff/skills/recall/SKILL.md"));
    assert!(
        skill.contains("newest first"),
        "later clean host publishes\n{skill}"
    );
    assert!(!project.exists(&format!("out/codex/{HANDOFF_HOOKS}")));
    let manifest: Value =
        serde_json::from_slice(&project.read(&manifest_path("codex", "handoff"))).unwrap();
    assert!(manifest.get("hooks").is_none(), "{manifest}");
}

#[test]
fn stale_output_of_an_unselected_plugin_does_not_withhold_a_filtered_build() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "first build");
    let memo_tree = snapshot(&project.root().join("out/claude-code/plugins/memo"));

    project.write(MEMO_HOOKS, ROUTED_MEMO);
    project.write(
        "plugins/handoff/hooks/hooks.json",
        HANDOFF.replace("\"timeout\":10", "\"timeout\":15"),
    );
    let built = project.run(&["build", "--plugin", "handoff", "--out", "out"]);
    succeeded(&built, "filtered build");
    assert!(!stderr(&built).contains("WLH008"), "{}", log(&built));
    assert_eq!(
        snapshot(&project.root().join("out/claude-code/plugins/memo")),
        memo_tree,
        "the unselected plugin's stale tree stays as it was"
    );
    for host in HOSTS {
        let handoff = text(&project.read(&format!("out/{host}/plugins/handoff/hooks/hooks.json")));
        assert!(handoff.contains("\"timeout\": 15"), "{host}\n{handoff}");
    }
}

/// A plugin filter is resolved before empty-hook pruning: a selected plugin whose hooks drop
/// still owns its stale output, and an all-dropped plugin remains selectable.
#[test]
fn plugin_filter_keeps_selected_plugins_whose_hooks_drop() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    project.plugin("quiet", QUIET, &["quiet.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "first build");
    let claude_tree = snapshot(&project.root().join("out/claude-code"));
    assert!(
        claude_tree.contains_key(MEMO_HOOKS),
        "the first build left the hook that becomes stale: {:?}",
        claude_tree.keys().collect::<Vec<_>>()
    );

    project.write(MEMO_HOOKS, ROUTED_MEMO);
    let built = project.run(&["build", "--plugin", "memo", "--out", "out"]);
    failed(&built, "filtered build over stale hook output");
    assert_containment_error(&built, "claude-code", "claude-code/plugins/memo", true);
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        claude_tree
    );
    let codex = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
    assert!(
        codex.contains("\"timeout\": 25"),
        "later clean host publishes\n{codex}"
    );

    let preview = project.run(&["preview", "--plugin", "quiet", "--target", "codex"]);
    succeeded(&preview, "preview of the all-dropped plugin");
    assert_empty_results(&stderr(&preview), &["quiet"], &["codex"], "preview");
    let linted = project.run(&["lint", "--plugin", "quiet"]);
    succeeded(&linted, "lint of the all-dropped plugin");
    assert_empty_results(&stderr(&linted), &["quiet"], &HOSTS, "lint");

    let fresh = project.run(&["build", "--plugin", "quiet", "--out", "out-quiet"]);
    succeeded(&fresh, "fresh build of the all-dropped plugin");
    assert_empty_results(&stderr(&fresh), &["quiet"], &HOSTS, "fresh build");
    for host in HOSTS {
        assert!(
            !project.exists(&format!("out-quiet/{host}/plugins/quiet")),
            "{host}: an all-dropped plugin emits no package"
        );
    }
}

/// Codex is the withheld host: its hooks-only package leaves the Codex plan while Claude Code,
/// earlier in registry order, publishes the new bytes and is not rolled back.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "checks the withheld and the published host on one fixture"
)]
fn stale_codex_package_withholds_codex_after_claude_code_publishes() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    succeeded(
        &project.run(&["build", "--out", "out", "--sourcemap"]),
        "first build",
    );
    let manifest: Value =
        serde_json::from_slice(&project.read(&manifest_path("codex", "memo"))).unwrap();
    assert_eq!(
        manifest["hooks"], "./hooks/hooks.json",
        "the prior Codex package points at its hooks"
    );
    let codex_tree = snapshot(&project.root().join("out/codex"));
    let codex_sidecar = project.read("out/.weaft/codex.sourcemap.json");
    let claude_sidecar = project.read(CLAUDE_SIDECAR);

    project.write(
        MEMO_HOOKS,
        retimed(MEMO).replace(
            r#""timeout":25"#,
            r#""timeout":25,"targets":{"codex":{"drop":true}}"#,
        ),
    );
    let built = project.run(&["build", "--out", "out", "--sourcemap"]);
    failed(&built, "build over a stale Codex package");
    assert_containment_error(&built, "codex", "codex/plugins/memo", true);
    let build_log = stderr(&built);
    assert_notices(
        &build_log,
        &[Notice {
            host: "codex",
            event: "SessionStart",
            matcher: None,
            pointer: "/hooks/SessionStart/0/hooks/0",
            outcome: Outcome::Withdrawn,
        }],
        &HOSTS,
        "withheld build",
    );
    assert_empty_results(&build_log, &["memo"], &["codex"], "withheld build");
    assert_eq!(snapshot(&project.root().join("out/codex")), codex_tree);
    assert_eq!(
        project.read("out/.weaft/codex.sourcemap.json"),
        codex_sidecar,
        "the withheld host keeps its sidecar"
    );
    assert_eq!(
        text(&project.read(&format!("out/claude-code/{MEMO_HOOKS}"))),
        retimed(MEMO_EMITTED),
        "the earlier clean host keeps its new bytes"
    );
    let sidecar_bytes = project.read(CLAUDE_SIDECAR);
    assert_ne!(
        sidecar_bytes, claude_sidecar,
        "the earlier clean host publishes a new sidecar"
    );
    let sidecar: Value = serde_json::from_slice(&sidecar_bytes).unwrap();
    let memo: Vec<_> = sidecar["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["path"] == MEMO_HOOKS)
        .collect();
    assert_eq!(memo.len(), 1, "{sidecar}");
    assert_eq!(
        memo[0]["fnv1a64"],
        weaft_hosts::sourcemap::fnv1a64_hex(retimed(MEMO_EMITTED).as_bytes()),
        "the sidecar hashes the new hook bytes\n{sidecar}"
    );
}

#[test]
fn stale_tree_outside_the_resolved_out_is_not_inspected() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    add_skill(&project, "memo");
    succeeded(
        &project.run(&["build"]),
        "first build into the default dist/",
    );
    let dist = snapshot(&project.root().join("dist"));
    assert!(
        dist.contains_key(&format!("claude-code/{MEMO_HOOKS}")),
        "the default build left the hook that would be stale: {:?}",
        dist.keys().collect::<Vec<_>>()
    );

    project.write(MEMO_HOOKS, ROUTED_MEMO);
    let built = project.run(&["build", "--out", "out2"]);
    succeeded(&built, "build into a fresh --out");
    assert!(!stderr(&built).contains("WLH008"), "{}", log(&built));
    assert_eq!(snapshot(&project.root().join("dist")), dist);
    assert!(!project.exists(&format!("out2/claude-code/{MEMO_HOOKS}")));
    let codex = text(&project.read(&format!("out2/codex/{MEMO_HOOKS}")));
    assert!(codex.contains("\"timeout\": 25"), "{codex}");
}

#[test]
fn direct_unlinked_republication_replaces_hook_bytes() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "first build");
    project.plugin("memo", &retimed(MEMO), &["memory-inject.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "republication");
    for host in HOSTS {
        assert_eq!(
            text(&project.read(&format!("out/{host}/{MEMO_HOOKS}"))),
            retimed(MEMO_EMITTED),
            "{host}"
        );
    }
}

fn hook_packages_with_independent_reviewers() -> Collection {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    for plugin in ["memo", "handoff"] {
        add_skill(&project, plugin);
        project.write(
            &format!("plugins/{plugin}/agents/reviewer.md"),
            format!(
                "---\nname: reviewer\ndescription: Reviews hooks.\n---\nReview {plugin} hooks.\n"
            ),
        );
    }
    let clean = project.run(&["build", "--out", "out-clean"]);
    succeeded(&clean, "build with roles in independent packages");
    for plugin in ["memo", "handoff"] {
        assert_eq!(
            text(&project.read(&format!(
                "out-clean/codex/plugins/{plugin}/roles/reviewer.md"
            ))),
            format!("Review {plugin} hooks.\n"),
        );
    }
    project
}

/// Independent role paths coexist until both sources are dispatched into the same package.
#[test]
fn collision_between_hook_bearing_packages_fails_the_host_filtered_and_unfiltered() {
    let project = hook_packages_with_independent_reviewers();
    project.write(
        "plugins/memo/plugin.yaml",
        format!("{PLUGIN_INFO}dependencies: [handoff@fixture-market]\n"),
    );
    project.write(
        "plugins/memo/skills/recall.md",
        "---\nname: recall\ndescription: Recalls notes.\n---\n{% if host.id == 'codex' %}{{ dispatch('reviewer') }}\n{{ dispatch('handoff@fixture-market:reviewer') }}{% endif %}\n",
    );
    let clash = |out: &Output, what: &str| {
        assert_eq!(out.status.code(), Some(1), "{what}\n{}", log(out));
        let diagnostics = stderr(out);
        let clashes: Vec<_> = diagnostics
            .lines()
            .filter(|line| line.starts_with("error[WLP015 "))
            .collect();
        assert_eq!(clashes.len(), 1, "{what}\n{}", log(out));
        for path in [
            "plugins/memo/roles/reviewer.md",
            "plugins/memo/agents/reviewer.md",
            "plugins/handoff/agents/reviewer.md",
        ] {
            assert!(clashes[0].contains(path), "{path}: {what}\n{}", log(out));
        }
    };
    for (out, filter) in [
        ("out-unfiltered", &[][..]),
        ("out-memo", &["--plugin", "memo"]),
    ] {
        let mut args = vec!["build", "--out", out];
        args.extend_from_slice(filter);
        let built = project.run(&args);
        clash(&built, &format!("build {filter:?}"));
        assert!(
            !project.exists(&format!("{out}/codex")),
            "codex withheld {filter:?}"
        );
        assert_eq!(
            text(&project.read(&format!("{out}/claude-code/{MEMO_HOOKS}"))),
            MEMO_EMITTED,
            "claude-code publishes the hook-bearing package {filter:?}"
        );

        let mut args = vec!["preview", "--target", "codex"];
        args.extend_from_slice(filter);
        let preview = project.run(&args);
        clash(&preview, &format!("preview {filter:?}"));
        assert!(preview.stdout.is_empty(), "{}", log(&preview));
        let mut args = vec!["preview", "--target", "claude-code"];
        args.extend_from_slice(filter);
        let preview = project.run(&args);
        succeeded(&preview, &format!("claude-code preview {filter:?}"));
        assert_eq!(
            preview_body(&stdout(&preview), MEMO_HOOKS),
            Some(MEMO_EMITTED.trim_end_matches('\n'))
        );
    }
}

#[cfg(unix)]
mod linked_destinations {
    use super::*;
    use std::os::unix::fs::symlink;

    /// Paths the clean host (and its sidecar) may change during a withheld build.
    const CLEAN_HOST: &[&str] = &["out/codex/", "out/.weaft/codex."];

    fn without(mut nodes: BTreeMap<String, Node>, prefixes: &[&str]) -> BTreeMap<String, Node> {
        nodes.retain(|path, _| !prefixes.iter().any(|prefix| path.starts_with(prefix)));
        nodes
    }

    /// Build with an unsafe destination, then check the host was withheld without side effects.
    /// With `--sourcemap`, the withheld host's prior sidecar is part of the compared tree.
    fn assert_withheld(project: &Collection, args: &[&str], destination: &str) {
        let sourcemap = args.contains(&"--sourcemap");
        assert_eq!(
            project.exists(CLAUDE_SIDECAR),
            sourcemap,
            "the first build left a sidecar iff it ran with --sourcemap"
        );
        let before = without(snapshot(project.root()), CLEAN_HOST);
        let built = project.run(args);
        failed(&built, "build into an unsafe destination");
        assert_containment_error(&built, "claude-code", destination, false);
        assert_eq!(
            project.exists(CLAUDE_SIDECAR),
            sourcemap,
            "the withheld host keeps its sidecar"
        );
        assert_eq!(
            without(snapshot(project.root()), CLEAN_HOST),
            before,
            "no new or changed files outside the clean host"
        );
        let codex = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
        assert!(
            codex.contains("\"timeout\": 25"),
            "later clean host publishes\n{codex}"
        );
        succeeded(
            &project.run(&["preview", "--target", "claude-code"]),
            "preview",
        );
        succeeded(&project.run(&["lint"]), "lint");
        succeeded(
            &project.run(&["build", "--zip", "--target", "claude-code", "--out", "zip"]),
            "ZIP",
        );
    }

    /// A first clean build, then a source change so the next build has new bytes to publish.
    fn published(sourcemap: bool) -> Collection {
        let project = Collection::new(BOTH, "");
        project.plugin("memo", MEMO, &["memory-inject.sh"]);
        let mut args = vec!["build", "--out", "out"];
        if sourcemap {
            args.push("--sourcemap");
        }
        succeeded(&project.run(&args), "first build");
        project.plugin("memo", &retimed(MEMO), &["memory-inject.sh"]);
        project
    }

    /// Replace an emitted leaf with a link into an unrelated tree.
    fn relink(project: &Collection, leaf: &str) {
        let path = project.root().join(leaf);
        let name = path.file_name().unwrap().to_owned();
        project.write(
            &format!("unrelated/{}", name.to_string_lossy()),
            "unrelated bytes\n",
        );
        fs::remove_file(&path).unwrap_or_else(|error| panic!("{leaf} was published: {error}"));
        symlink(project.root().join("unrelated").join(name), &path).unwrap();
    }

    #[test]
    fn linked_package_directory_withholds_the_host_without_side_effects() {
        let project = Collection::new(BOTH, "");
        project.plugin("memo", &retimed(MEMO), &["memory-inject.sh"]);
        project.write("unrelated/keep.txt", "unrelated tree\n");
        fs::create_dir_all(project.root().join("out/claude-code/plugins")).unwrap();
        symlink(
            project.root().join("unrelated"),
            project.root().join("out/claude-code/plugins/memo"),
        )
        .unwrap();
        assert_withheld(
            &project,
            &["build", "--out", "out"],
            "claude-code/plugins/memo",
        );
    }

    #[test]
    fn linked_leaves_withhold_the_host_without_side_effects() {
        for (leaf, sourcemap) in [
            (format!("claude-code/{MEMO_HOOKS}"), true),
            (
                "claude-code/plugins/memo/scripts/memory-inject.sh".to_owned(),
                false,
            ),
            (
                "claude-code/plugins/memo/.claude-plugin/plugin.json".to_owned(),
                false,
            ),
            (
                "claude-code/.claude-plugin/marketplace.json".to_owned(),
                false,
            ),
            (".weaft/claude-code.sourcemap.json".to_owned(), true),
        ] {
            let project = published(sourcemap);
            relink(&project, &format!("out/{leaf}"));
            let mut args = vec!["build", "--out", "out"];
            if sourcemap {
                args.push("--sourcemap");
            }
            assert_withheld(&project, &args, &leaf);
        }
    }

    #[test]
    fn non_regular_hook_destination_withholds_the_host() {
        let project = published(false);
        let leaf = project.root().join(format!("out/claude-code/{MEMO_HOOKS}"));
        fs::remove_file(&leaf).unwrap();
        fs::create_dir(&leaf).unwrap();
        assert_withheld(
            &project,
            &["build", "--out", "out"],
            &format!("claude-code/{MEMO_HOOKS}"),
        );
    }

    /// A host that carries no hooks keeps the ordinary writer, which follows links (ADR-0027 §5).
    #[test]
    fn hookless_build_writes_through_a_linked_host_or_package_directory() {
        for (linked, target) in [
            ("out/claude-code", "elsewhere"),
            ("out/claude-code/plugins/recall", "elsewhere/plugins/recall"),
        ] {
            let project = Collection::new(BOTH, "");
            project.write("plugins/recall/plugin.yaml", PLUGIN_INFO);
            add_skill(&project, "recall");
            fs::create_dir_all(project.root().join(target)).unwrap();
            fs::create_dir_all(project.root().join(linked).parent().unwrap()).unwrap();
            symlink(project.root().join(target), project.root().join(linked)).unwrap();

            let built = project.run(&["build", "--out", "out"]);
            succeeded(&built, &format!("hookless build through linked {linked}"));
            assert!(!stderr(&built).contains("[WLH008 "), "{}", log(&built));
            assert!(
                project.exists("elsewhere/plugins/recall/skills/recall/SKILL.md"),
                "{linked}: the skill is written through the link\n{}",
                log(&built)
            );
        }
    }

    #[test]
    fn linked_hook_leaf_into_an_excluded_sibling_package_withholds_the_host() {
        let project = Collection::new(BOTH, "");
        project.plugin("memo", MEMO, &["memory-inject.sh"]);
        project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
        succeeded(&project.run(&["build", "--out", "out"]), "first build");
        project.plugin("memo", &retimed(MEMO), &["memory-inject.sh"]);
        let leaf = project.root().join(format!("out/claude-code/{MEMO_HOOKS}"));
        fs::remove_file(&leaf).unwrap();
        symlink("../../handoff/hooks/hooks.json", &leaf).unwrap();
        assert_withheld(
            &project,
            &["build", "--plugin", "memo", "--out", "out"],
            &format!("claude-code/{MEMO_HOOKS}"),
        );
    }
}

const ADAPTED: &str = r#"{"hooks":{"SessionStart":[{"matcher":"startup|clear|compact","hooks":[
    {"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/start.sh","targets":{"codex":{"adapt":true}}}
]}]}}"#;

#[test]
fn adapted_commands_ship_only_with_the_target_plugin() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", ADAPTED, &["start.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "adapted package");
    let adapter = "plugins/memo/scripts/weaft-adapter.py";
    assert!(!project.exists(&format!("out/claude-code/{adapter}")));
    let installed = project.read(&format!("out/codex/{adapter}"));
    let hooks = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
    assert!(hooks.contains("scripts/weaft-adapter.py"));
    succeeded(
        &project.run(&["build", "--zip", "--target", "codex", "--out", "zip"]),
        "ZIP",
    );
    let members = read_stored_zip(&project.root().join("zip/codex.zip"));
    assert_eq!(members[adapter].as_ref(), Some(&installed));
    assert_eq!(
        zip_modes(&project.read("zip/codex.zip"))[adapter],
        0o100_755
    );
}

#[test]
fn adapter_requires_handler_and_reserved_path() {
    for scripts in [&[][..], &["start.sh", "weaft-adapter.py"][..]] {
        let project = Collection::new("codex", "");
        project.plugin("memo", ADAPTED, scripts);
        let result = project.run(&["build", "--out", "out"]);
        assert!(!result.status.success());
        assert!(
            stderr(&result).contains(if scripts.is_empty() {
                "start.sh"
            } else {
                "weaft-adapter.py"
            }),
            "{}",
            stderr(&result)
        );
        assert!(!project.exists(&format!("out/codex/{MEMO_HOOKS}")));
    }
}
