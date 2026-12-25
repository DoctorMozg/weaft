use super::*;

// Canonical (2-space, source-ordered) hook documents: authored sources with ADR-0028 `targets`
// routes, and the bytes each host must emit. `*_STRIPPED` is the source minus compiler keys
// (Claude identity).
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

#[test]
fn an_invalid_field_withholds_its_hosts_route_notices() {
    check_notices_after_compile_failure(false);
}

#[test]
fn a_fatal_render_withholds_its_hosts_route_notices() {
    check_notices_after_compile_failure(true);
}
