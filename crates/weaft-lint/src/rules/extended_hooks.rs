//! Static schema and script checks for installed hooks.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use regex_syntax::ast::{ErrorKind, parse::Parser};
use serde_json::{Map, Value};

use super::extended_plugins::{excluded, plain_metadata};
use crate::context::{CheckedFile, Context};
use crate::discovery::{FileKind, normalize_from};
use crate::finding::{Finding, Severity};
use crate::hosts::rules::{Rule, WLH001, WLH002, WLH003, WLH004};
use crate::hosts::{HookGrouping, hook_dialect};
use crate::spec::{Basis, Example, RuleSpec};

const CLAUDE: &str = "claude-code";
const CURSOR: &str = "cursor";
const CODEX: &str = "codex";
const ANTIGRAVITY: &str = "antigravity";
const HOSTS: &[&str] = &[CLAUDE, CURSOR];
const SCRIPT_HOSTS: &[&str] = &[CLAUDE, CURSOR, CODEX, ANTIGRAVITY];
const SOURCE: &str = "https://code.claude.com/docs/en/hooks";
const CHECKED: &str = "2026-12-13";
const SCRIPT_EVIDENCE_CHECKED: &str = "2026-12-13 (Claude Code), 2026-12-18 (Antigravity)";
const SETTINGS: &str = ".claude/settings.json";
const SCRIPT: &str = ".claude/hooks/check.sh";
const SAFE_SCRIPT: &str = "#!/usr/bin/env bash\nset -o pipefail\nyes | head -n 1 || true\n";
const LITERAL: &str = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"bash","args":["${CLAUDE_PROJECT_DIR}/.claude/hooks/check.sh"]}]}]}}"#;

pub const SPECS: &[RuleSpec] = &[
    RuleSpec {
        rule: &WLH001,
        basis: Basis::Hard,
        default: Severity::Warning,
        trigger: "An evidenced Claude or Cursor hook configuration has malformed JSON, a verifiably invalid field or matcher, or an unrecognized event.",
        hosts: HOSTS,
        source: SOURCE,
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(SETTINGS, LITERAL), (SCRIPT, SAFE_SCRIPT)],
            config: "",
        },
        fail: Example {
            files: &[(
                SETTINGS,
                r#"{"hooks":{"PreToolUse":[{"matcher":"[","hooks":[{"type":"command","command":"true"}]}]}}"#,
            )],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLH002,
        basis: Basis::Hard,
        default: Severity::Warning,
        trigger: "A hook invokes a missing static script in a known runtime root, or directly invokes a file with no Unix execute bit.",
        hosts: SCRIPT_HOSTS,
        source: "[Claude Code hook paths](https://code.claude.com/docs/en/hooks#reference-scripts-by-path), [Antigravity plugin lifecycle hooks](https://antigravity.google/docs/build-plugins/#lifecycle-hooks)",
        checked_on: SCRIPT_EVIDENCE_CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(SETTINGS, LITERAL), (SCRIPT, SAFE_SCRIPT)],
            config: "",
        },
        fail: Example {
            files: &[(SETTINGS, LITERAL)],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLH003,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A known shell expands an unquoted hook root, or uses a computed script path or inline interpreter code covered by the authoring profile.",
        hosts: SCRIPT_HOSTS,
        source: "[Claude Code command forms](https://code.claude.com/docs/en/hooks#exec-form-and-shell-form), [Antigravity native hook schema](https://antigravity.google/docs/hooks/#schema-and-file-format)",
        checked_on: SCRIPT_EVIDENCE_CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(SETTINGS, LITERAL), (SCRIPT, SAFE_SCRIPT)],
            config: "",
        },
        fail: Example {
            files: &[
                (
                    SETTINGS,
                    r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"bash ${CLAUDE_PROJECT_DIR}/.claude/hooks/check.sh","shell":"bash"}]}]}}"#,
                ),
                (SCRIPT, SAFE_SCRIPT),
            ],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLH004,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A hook uses a provable unsafe shell idiom or returns compaction context the event does not apply.",
        hosts: HOSTS,
        source: SOURCE,
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(SETTINGS, LITERAL), (SCRIPT, SAFE_SCRIPT)],
            config: "",
        },
        fail: Example {
            files: &[
                (SETTINGS, LITERAL),
                (
                    SCRIPT,
                    "#!/usr/bin/env bash\nset -o pipefail\nyes | head -n 1\n",
                ),
            ],
            config: "",
        },
    },
];

const CLAUDE_EVENTS: &[&str] = &[
    "CwdChanged",
    "DirectoryAdded",
    "ConfigChange",
    "Elicitation",
    "ElicitationResult",
    "FileChanged",
    "InstructionsLoaded",
    "Interrupt",
    "MessageDisplay",
    "Notification",
    "PermissionRequest",
    "PermissionDenied",
    "PostCompact",
    "PostModelSwitch",
    "PostToolBatch",
    "PostToolUse",
    "PostToolUseFailure",
    "PreCompact",
    "PreModelSwitch",
    "PreSkillShellCommand",
    "PreToolUse",
    "SessionEnd",
    "SessionStart",
    "Setup",
    "Stop",
    "StopFailure",
    "SubagentStart",
    "SubagentStop",
    "TaskCompleted",
    "TeammateIdle",
    "UserPromptExpansion",
    "UserPromptSubmit",
    "WorktreeCreate",
    "WorktreeRemove",
];

const CURSOR_EVENTS: &[&str] = &[
    "afterAgentResponse",
    "afterAgentThought",
    "afterFileEdit",
    "afterMCPExecution",
    "afterShellExecution",
    "afterTabFileEdit",
    "beforeMCPExecution",
    "beforeReadFile",
    "beforeShellExecution",
    "beforeSubmitPrompt",
    "beforeTabFileRead",
    "postToolUse",
    "postToolUseFailure",
    "preCompact",
    "preToolUse",
    "sessionEnd",
    "sessionStart",
    "stop",
    "subagentStart",
    "subagentStop",
    "workspaceOpen",
];

struct HookFile<'a> {
    ctx: &'a Context,
    file: &'a CheckedFile,
    host: &'static str,
    plugin: Option<&'a str>,
    project: Option<&'a str>,
}

impl<'a> HookFile<'a> {
    fn new(ctx: &'a Context, file: &'a CheckedFile, host: &'static str) -> Self {
        let plugin = ctx.discovery.plugin_root(host, &file.rel);
        let layouts = if host == CLAUDE {
            &[SETTINGS, ".claude/settings.local.json"][..]
        } else {
            &[".cursor/hooks.json"]
        };
        let project = if plugin.is_none() {
            let settings_root = layouts.iter().find_map(|layout| {
                let root = file.rel.strip_suffix(layout)?;
                if root.is_empty() {
                    Some(root)
                } else {
                    root.strip_suffix('/')
                }
            });
            let prompt_root =
                [".claude/skills/", ".claude/agents/"]
                    .into_iter()
                    .find_map(|layout| {
                        let (root, _) = file.rel.split_once(layout)?;
                        if root.is_empty() {
                            Some(root)
                        } else {
                            root.strip_suffix('/')
                        }
                    });
            settings_root
                .or(prompt_root)
                .filter(|root| ctx.virtual_assets.is_some() || known_checkout(ctx, root))
        } else {
            None
        };
        Self {
            ctx,
            file,
            host,
            plugin,
            project,
        }
    }

    fn finding(&self, rule: &'static Rule, subject: &str, message: impl AsRef<str>) -> Finding {
        Finding::new(
            rule,
            Severity::Warning,
            &self.file.rel,
            format!("{subject}: {}", message.as_ref()),
        )
        .for_host(self.host)
    }

    fn schema(&self, findings: &mut Vec<Finding>, subject: &str, message: impl AsRef<str>) {
        findings.push(self.finding(&WLH001, subject, message));
    }

    fn document(&self, findings: &mut Vec<Finding>) {
        if matches!(
            self.file.kind,
            FileKind::ClaudeSkill | FileKind::ClaudeSubagent
        ) {
            self.frontmatter_hooks(findings);
            return;
        }
        let data: Value = match serde_json::from_str(&self.file.contents) {
            Ok(data) => data,
            Err(error) => {
                if self.file.kind == FileKind::HookConfig
                    || self.file.kind == FileKind::HostSettings
                {
                    let message = format!("Malformed hook JSON: {error}");
                    findings.push(
                        Finding::new(&WLH001, Severity::Warning, &self.file.rel, message)
                            .at(Some(error.line()), Some(error.column()))
                            .for_host(self.host),
                    );
                }
                return;
            },
        };
        if self.file.kind == FileKind::MarketplaceManifest {
            self.marketplace_hooks(&data, findings);
            return;
        }
        if self.host == ANTIGRAVITY {
            self.plugin_groups(&data, findings);
            return;
        }
        if !data.is_object() {
            self.schema(findings, "Hook configuration", "expected a JSON object");
            return;
        }
        if self.host == CURSOR
            && self.file.kind == FileKind::HookConfig
            && data
                .get("version")
                .and_then(Value::as_u64)
                .is_none_or(|version| version == 0)
        {
            self.schema(
                findings,
                "Hook configuration",
                "expected a positive integer in `version`",
            );
        }
        let Some(hooks) = data.get("hooks") else {
            if self.file.kind == FileKind::HookConfig {
                self.schema(findings, "Hook configuration", "expected a `hooks` object");
            }
            return;
        };
        if self.file.kind == FileKind::PluginManifest
            && matches!(hooks, Value::String(_) | Value::Array(_))
        {
            return;
        }
        self.events(hooks, "", findings);
    }

    fn plugin_groups(&self, data: &Value, findings: &mut Vec<Finding>) {
        let Some(groups) = data.as_object() else {
            return;
        };
        for (plugin, events) in groups {
            self.events(events, &format!("{plugin}."), findings);
        }
    }

    fn frontmatter_hooks(&self, findings: &mut Vec<Finding>) {
        if self.file.kind == FileKind::ClaudeSubagent && self.plugin.is_some() {
            return;
        }
        if let Some(hooks) = self
            .file
            .frontmatter
            .as_ref()
            .and_then(|frontmatter| frontmatter.mapping.as_ref())
            .and_then(|mapping| mapping.get("hooks"))
            .and_then(|hooks| serde_json::to_value(hooks).ok())
        {
            self.events(&hooks, "", findings);
        }
    }

    fn marketplace_hooks(&self, data: &Value, findings: &mut Vec<Finding>) {
        let Some(entries) = data.get("plugins").and_then(Value::as_array) else {
            return;
        };
        for (index, entry) in entries.iter().enumerate() {
            let Some(hooks) = entry.get("hooks") else {
                continue;
            };
            let source = entry.get("source").and_then(Value::as_str);
            if source.is_none_or(|source| source != "." && !source.starts_with("./")) {
                continue;
            }
            let root = self
                .file
                .rel
                .strip_suffix(".claude-plugin/marketplace.json")
                .map(|root| root.trim_end_matches('/'));
            let plugin = root.and_then(|root| normalize_from(root, source?));
            let subject = format!("plugins[{index}].hooks.");
            let scope = HookFile {
                plugin: plugin.as_deref(),
                ..*self
            };
            scope.events(hooks, &subject, findings);
        }
    }

    fn events(&self, hooks: &Value, prefix: &str, findings: &mut Vec<Finding>) {
        let Some(events) = hooks.as_object() else {
            self.schema(
                findings,
                "Hook configuration",
                "expected `hooks` to be an object",
            );
            return;
        };
        for (event, groups) in events {
            let subject = format!("{prefix}{event}");
            let grouping = match self.host {
                CLAUDE => CLAUDE_EVENTS
                    .contains(&event.as_str())
                    .then_some(HookGrouping::Grouped),
                CURSOR => CURSOR_EVENTS
                    .contains(&event.as_str())
                    .then_some(HookGrouping::Flat),
                host => hook_dialect(host)
                    .and_then(|dialect| dialect.event(event))
                    .map(|rule| rule.grouping),
            };
            let Some(grouping) = grouping else {
                self.schema(findings, &subject, "unrecognized hook event for this host");
                continue;
            };
            let Some(groups) = groups.as_array() else {
                self.schema(findings, &subject, "expected an array");
                continue;
            };
            for (index, group) in groups.iter().enumerate() {
                let subject = format!("{prefix}{event}[{index}]");
                if grouping == HookGrouping::Flat {
                    self.handler(group, event, &subject, findings);
                } else {
                    let Some(group) = group.as_object() else {
                        self.schema(findings, &subject, "expected a matcher group object");
                        continue;
                    };
                    self.matcher(group, findings, &subject);
                    let Some(handlers) = group.get("hooks").and_then(Value::as_array) else {
                        self.schema(
                            findings,
                            &subject,
                            "expected a `hooks` array in the matcher group",
                        );
                        continue;
                    };
                    for (handler_index, handler) in handlers.iter().enumerate() {
                        let subject = format!("{subject}.hooks[{handler_index}]");
                        self.handler(handler, event, &subject, findings);
                    }
                }
            }
        }
    }

    fn matcher(&self, group: &Map<String, Value>, findings: &mut Vec<Finding>, subject: &str) {
        let Some(value) = group.get("matcher") else {
            return;
        };
        let Some(pattern) = value.as_str() else {
            self.schema(findings, subject, "expected `matcher` to be a string");
            return;
        };
        if invalid_matcher(pattern) {
            self.schema(findings, subject, format!("malformed matcher `{pattern}`"));
        }
    }

    fn handler(&self, value: &Value, event: &str, subject: &str, findings: &mut Vec<Finding>) {
        let Some(handler) = value.as_object() else {
            self.schema(findings, subject, "expected a handler object");
            return;
        };
        let kind = match handler.get("type") {
            Some(Value::String(name)) => Some(name.as_str()),
            None if self.host == CURSOR => Some("command"),
            None => hook_dialect(self.host).and_then(|dialect| dialect.default_handler_type),
            _ => None,
        };
        let Some(kind) = kind else {
            self.schema(findings, subject, "expected a string handler `type`");
            return;
        };
        let runner = Runner {
            file: self,
            event,
            subject,
        };
        match self.host {
            CURSOR => {
                self.matcher(handler, findings, subject);
                self.cursor_handler(handler, kind, subject, findings);
            },
            CLAUDE => self.claude_handler(handler, kind, &runner, findings),
            _ => {},
        }
        self.handler_keys(handler, kind, subject, findings);
        if kind == "command" {
            runner.command(handler, findings);
        }
    }

    fn handler_keys(
        &self,
        handler: &Map<String, Value>,
        kind: &str,
        subject: &str,
        findings: &mut Vec<Finding>,
    ) {
        let common: &[&str] = if self.host == CLAUDE {
            &["type", "if", "timeout", "statusMessage", "once"]
        } else {
            &[
                "type",
                "command",
                "timeout",
                "loop_limit",
                "failClosed",
                "matcher",
            ]
        };
        let fields: &[&str] = match (self.host, kind) {
            (CLAUDE, "command") => &[
                "command",
                "args",
                "async",
                "asyncRewake",
                "shell",
                "onFailure",
            ],
            (CLAUDE, "http") => &["url", "headers", "allowedEnvVars", "onFailure"],
            (CLAUDE, "mcp_tool") => &["server", "tool", "input", "onFailure"],
            (CLAUDE | CURSOR, "prompt" | "agent") => &["prompt", "model"],
            (CURSOR, "command") => &[],
            _ => return,
        };
        for key in handler.keys() {
            let known = common.contains(&key.as_str())
                || fields.contains(&key.as_str())
                || self.host == CLAUDE && matches!(key.as_str(), "args" | "shell" | "onFailure");
            if !known {
                self.schema(
                    findings,
                    subject,
                    format!("unrecognized hook handler key `{key}`"),
                );
            }
        }
    }

    fn claude_handler(
        &self,
        handler: &Map<String, Value>,
        kind: &str,
        runner: &Runner<'_>,
        findings: &mut Vec<Finding>,
    ) {
        let subject = runner.subject;
        self.field_types(
            handler,
            subject,
            findings,
            &[
                ("once", Value::is_boolean, "a boolean"),
                ("if", Value::is_string, "a string"),
                ("timeout", Value::is_number, "a number"),
                ("statusMessage", Value::is_string, "a string"),
            ],
        );
        if let Some(condition) = handler.get("if").and_then(Value::as_str) {
            self.claude_condition(condition, runner, findings);
        }
        if matches!(
            self.file.kind,
            FileKind::HostSettings | FileKind::ClaudeSubagent
        ) && handler.get("once").and_then(Value::as_bool) == Some(true)
        {
            self.schema(
                findings,
                subject,
                "`once` is only honored in skill frontmatter",
            );
        }
        if let Some(on_failure) = handler.get("onFailure") {
            if !matches!(on_failure.as_str(), Some("continue" | "block")) {
                self.schema(
                    findings,
                    subject,
                    "expected `onFailure` to be `continue` or `block`",
                );
            } else if !matches!(kind, "command" | "http" | "mcp_tool") {
                self.schema(
                    findings,
                    subject,
                    "`onFailure` only applies to command, HTTP and MCP tool handlers",
                );
            }
        }
        if kind == "command" {
            self.claude_command(handler, subject, findings);
        } else {
            self.claude_payload(handler, kind, runner, findings);
        }
    }

    fn claude_condition(&self, condition: &str, runner: &Runner<'_>, findings: &mut Vec<Finding>) {
        let subject = runner.subject;
        if !single_condition(condition) {
            self.schema(
                findings,
                subject,
                "`if` must contain a single permission rule",
            );
        } else if !matches!(
            runner.event,
            "PreToolUse"
                | "PostToolUse"
                | "PostToolUseFailure"
                | "PermissionRequest"
                | "PermissionDenied"
                | "PreSkillShellCommand"
        ) {
            self.schema(
                findings,
                subject,
                "`if` is unsupported for this event and prevents the hook from running",
            );
        }
    }

    fn claude_command(
        &self,
        handler: &Map<String, Value>,
        subject: &str,
        findings: &mut Vec<Finding>,
    ) {
        self.field_types(
            handler,
            subject,
            findings,
            &[
                ("async", Value::is_boolean, "a boolean"),
                ("asyncRewake", Value::is_boolean, "a boolean"),
            ],
        );
        if handler
            .get("shell")
            .is_some_and(|shell| !matches!(shell.as_str(), Some("bash" | "powershell")))
        {
            self.schema(
                findings,
                subject,
                "expected `shell` to be `bash` or `powershell`",
            );
        }
    }

    fn claude_payload(
        &self,
        handler: &Map<String, Value>,
        kind: &str,
        runner: &Runner<'_>,
        findings: &mut Vec<Finding>,
    ) {
        let subject = runner.subject;
        for key in ["args", "shell"] {
            if handler.contains_key(key) {
                self.schema(
                    findings,
                    subject,
                    format!("`{key}` only applies to command handlers"),
                );
            }
        }
        match kind {
            "http" => {
                self.required_string(handler, "url", subject, findings);
                self.field_types(
                    handler,
                    subject,
                    findings,
                    &[
                        ("headers", string_map, "an object with string values"),
                        ("allowedEnvVars", string_array, "an array of strings"),
                    ],
                );
            },
            "mcp_tool" => {
                self.required_string(handler, "server", subject, findings);
                self.required_string(handler, "tool", subject, findings);
                self.field_types(
                    handler,
                    subject,
                    findings,
                    &[("input", Value::is_object, "an object")],
                );
            },
            "agent" | "prompt" => {
                self.required_string(handler, "prompt", subject, findings);
                if handler
                    .get("prompt")
                    .and_then(Value::as_str)
                    .is_some_and(|prompt| ineffective_context(runner.event, prompt))
                {
                    findings.push(self.finding(&WLH004, subject, "this compaction event does not inject `additionalContext` into the conversation"));
                }
            },
            _ => self.schema(
                findings,
                subject,
                format!("unrecognized handler type `{kind}`"),
            ),
        }
    }

    fn cursor_handler(
        &self,
        handler: &Map<String, Value>,
        kind: &str,
        subject: &str,
        findings: &mut Vec<Finding>,
    ) {
        self.field_types(
            handler,
            subject,
            findings,
            &[
                ("timeout", Value::is_number, "a number"),
                ("failClosed", Value::is_boolean, "a boolean"),
                (
                    "loop_limit",
                    nonnegative_or_null,
                    "a nonnegative integer or null",
                ),
            ],
        );
        match kind {
            "command" => {},
            "prompt" if self.plugin.is_none() => {
                self.required_string(handler, "prompt", subject, findings);
            },
            "prompt" => self.schema(
                findings,
                subject,
                "Cursor plugin hooks only support command handlers",
            ),
            _ => self.schema(
                findings,
                subject,
                format!("unrecognized handler type `{kind}`"),
            ),
        }
    }

    fn required_string(
        &self,
        handler: &Map<String, Value>,
        key: &str,
        subject: &str,
        findings: &mut Vec<Finding>,
    ) {
        if handler
            .get(key)
            .and_then(Value::as_str)
            .is_none_or(|value| value.trim().is_empty())
        {
            self.schema(
                findings,
                subject,
                format!("expected a nonempty `{key}` string"),
            );
        }
    }

    fn field_types(
        &self,
        values: &Map<String, Value>,
        subject: &str,
        findings: &mut Vec<Finding>,
        fields: &[FieldType],
    ) {
        for (key, valid, expected) in fields {
            if values.get(*key).is_some_and(|value| !valid(value)) {
                self.schema(
                    findings,
                    subject,
                    format!("expected `{key}` to be {expected}"),
                );
            }
        }
    }
}

type FieldType = (&'static str, fn(&Value) -> bool, &'static str);

fn string_map(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|values| values.values().all(Value::is_string))
}

fn string_array(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|values| values.iter().all(Value::is_string))
}

fn nonnegative_or_null(value: &Value) -> bool {
    value.is_null() || value.is_u64()
}

fn single_condition(condition: &str) -> bool {
    let condition = condition.trim();
    let Some((tool, pattern)) = condition.split_once('(') else {
        return !condition.is_empty() && !condition.contains([' ', '\t', '&', '|', ')']);
    };
    let Some(pattern) = pattern.strip_suffix(')') else {
        return false;
    };
    !tool.is_empty()
        && !tool.contains([' ', '\t', '&', '|', ')'])
        && !pattern.contains(") && ")
        && !pattern.contains(") || ")
}

fn invalid_matcher(pattern: &str) -> bool {
    if matches!(pattern, "" | "*")
        || pattern.contains("(?")
        || pattern.contains("\\k")
        || unsupported_class_syntax(pattern)
        || pattern
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0] == b'\\' && pair[1].is_ascii_digit())
    {
        return false;
    }
    Parser::new().parse(pattern).is_err_and(|error| {
        matches!(
            error.kind(),
            ErrorKind::ClassUnclosed
                | ErrorKind::GroupUnclosed
                | ErrorKind::GroupUnopened
                | ErrorKind::EscapeUnexpectedEof
                | ErrorKind::RepetitionMissing
        )
    })
}

fn unsupported_class_syntax(pattern: &str) -> bool {
    let mut in_class = false;
    let mut chars = pattern.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\\' => {
                chars.next();
            },
            '[' if in_class || chars.peek() == Some(&']') => return true,
            '[' => {
                if chars.peek() == Some(&'^') {
                    chars.next();
                    if chars.peek() == Some(&']') {
                        return true;
                    }
                }
                in_class = true;
            },
            ']' => in_class = false,
            _ => {},
        }
    }
    false
}

fn known_checkout(ctx: &Context, root: &str) -> bool {
    normalize_from(root, ".git").is_some_and(|marker| {
        plain_metadata(&ctx.root, Path::new(&marker)).is_ok_and(|metadata| {
            metadata.is_some_and(|metadata| metadata.is_file() || metadata.is_dir())
        })
    })
}

pub(crate) fn check(ctx: &Context, findings: &mut Vec<Finding>) {
    for file in &ctx.files {
        for host in SCRIPT_HOSTS
            .iter()
            .copied()
            .filter(|host| ctx.host_reads(host, file))
        {
            if matches!(host, CODEX | ANTIGRAVITY) {
                package_script_checks(ctx, file, host, findings);
                continue;
            }
            let applicable = matches!(file.kind, FileKind::HookConfig | FileKind::HostSettings)
                || (host == CLAUDE
                    && matches!(
                        file.kind,
                        FileKind::PluginManifest
                            | FileKind::MarketplaceManifest
                            | FileKind::ClaudeSkill
                            | FileKind::ClaudeSubagent
                    ));
            if applicable {
                HookFile::new(ctx, file, host).document(findings);
            }
        }
    }
}

/// Keep schema advisories on their existing hosts.
fn package_script_checks(
    ctx: &Context,
    file: &CheckedFile,
    host: &'static str,
    findings: &mut Vec<Finding>,
) {
    if file.kind != FileKind::HookConfig || ctx.discovery.plugin_root(host, &file.rel).is_none() {
        return;
    }
    let mut package = Vec::new();
    HookFile::new(ctx, file, host).document(&mut package);
    findings.extend(
        package
            .into_iter()
            .filter(|finding| [&WLH002, &WLH003].contains(&finding.rule())),
    );
}

#[derive(Clone, Copy)]
enum Shell {
    Posix,
    Pwsh,
    Unknown,
}

#[derive(Clone, Copy)]
enum Syntax {
    Literal,
    Posix,
    PowerShell,
}

#[derive(Clone, Copy)]
enum RunMode {
    Direct,
    Interpreted(Shell),
    Other,
}

struct Runner<'a> {
    file: &'a HookFile<'a>,
    event: &'a str,
    subject: &'a str,
}

struct ResolvedScript {
    relative: String,
    bundled: bool,
}

impl Runner<'_> {
    fn command(&self, handler: &Map<String, Value>, findings: &mut Vec<Finding>) {
        let Some(command) = handler
            .get("command")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
        else {
            self.file.schema(
                findings,
                self.subject,
                "expected a nonempty `command` string",
            );
            return;
        };
        if let Some(args) = handler.get("args").filter(|_| self.file.host == CLAUDE) {
            let Some(args) = args
                .as_array()
                .and_then(|args| args.iter().map(Value::as_str).collect::<Option<Vec<_>>>())
            else {
                self.file.schema(
                    findings,
                    self.subject,
                    "expected `args` to be an array of strings",
                );
                return;
            };
            if !command.contains(['/', '\\']) && command.contains(char::is_whitespace) {
                self.file.schema(
                    findings,
                    self.subject,
                    "exec form expects one program in `command`; put its arguments in `args`",
                );
                return;
            }
            self.invocation(command, &args, Syntax::Literal, findings);
            return;
        }
        let shell = match handler.get("shell").and_then(Value::as_str) {
            Some("bash") if self.file.host == CLAUDE => Shell::Posix,
            Some("powershell") if self.file.host == CLAUDE => Shell::Pwsh,
            Some(_) if self.file.host == CLAUDE => return,
            _ if cfg!(unix) && self.file.ctx.virtual_assets.is_none() => Shell::Posix,
            // Planned package hooks run under the host's POSIX command form at a known plugin root.
            _ if self.file.ctx.virtual_assets.is_some()
                && self.file.plugin.is_some()
                && self.file.file.kind == FileKind::HookConfig =>
            {
                Shell::Posix
            },
            _ => Shell::Unknown,
        };
        self.shell_command(command, shell, findings);
    }

    fn warn(&self, rule: &'static Rule, message: impl AsRef<str>, findings: &mut Vec<Finding>) {
        findings.push(self.file.finding(rule, self.subject, message));
    }

    fn shell_command(&self, command: &str, shell: Shell, findings: &mut Vec<Finding>) {
        match shell {
            Shell::Posix => {
                self.posix_text(command, None, findings);
                self.simple_invocation(command, Syntax::Posix, findings);
            },
            Shell::Pwsh => {
                if let Some(script) = command
                    .trim()
                    .strip_prefix("& \"")
                    .and_then(|text| text.strip_suffix('"'))
                    .filter(|path| !path.contains(['"', '`']))
                {
                    self.inspect(
                        script,
                        Syntax::PowerShell,
                        RunMode::Interpreted(Shell::Pwsh),
                        findings,
                    );
                }
            },
            Shell::Unknown
                if !command.contains(['"', '\'', '\\', '$', '*', '?', '[', ']', '~']) =>
            {
                self.simple_invocation(command, Syntax::Literal, findings);
            },
            Shell::Unknown => {},
        }
    }

    fn simple_invocation(&self, command: &str, syntax: Syntax, findings: &mut Vec<Finding>) {
        let Some(words) = simple_words(command) else {
            return;
        };
        let Some((program, args)) = words.split_first() else {
            return;
        };
        if !program.literal_dollar && !args.iter().take(2).any(|word| word.literal_dollar) {
            let args: Vec<_> = args.iter().map(|word| word.text.as_str()).collect();
            self.invocation(&program.text, &args, syntax, findings);
        }
    }

    fn invocation(
        &self,
        command: &str,
        args: &[&str],
        syntax: Syntax,
        findings: &mut Vec<Finding>,
    ) {
        let program = command.rsplit('/').next().unwrap_or(command);
        if matches!(syntax, Syntax::Posix) && matches!(program, "." | "source") {
            if let Some(path) = args.first().filter(|path| path.contains('/')) {
                self.inspect(path, syntax, RunMode::Interpreted(Shell::Posix), findings);
            }
            return;
        }
        let (shell, flags): (Option<Shell>, &[&str]) = match program {
            "sh" | "bash" | "dash" | "ksh" | "zsh" => (Some(Shell::Posix), &["-c", "-lc"][..]),
            "pwsh" | "powershell" => (Some(Shell::Pwsh), &["-Command", "-EncodedCommand"]),
            "python" | "python3" | "ruby" | "perl" | "node" | "deno" | "bun" => {
                (None, &["-c", "-e", "--eval"])
            },
            _ => {
                if command.contains('/') {
                    self.inspect(command, syntax, RunMode::Direct, findings);
                }
                return;
            },
        };
        let Some(first) = args.first().copied() else {
            return;
        };
        if flags.contains(&first) {
            if self.file.ctx.profiles.contains("authoring") && args.len() > 1 {
                self.warn(
                    &WLH003,
                    format!("inline interpreter code in `{program}`; move the hook to a script"),
                    findings,
                );
            }
            if let Some(code) = args.get(1).filter(|_| matches!(shell, Some(Shell::Posix))) {
                self.posix_text(code, None, findings);
            }
            return;
        }
        let target = if first == "--" || first.eq_ignore_ascii_case("-File") {
            args.get(1).copied()
        } else {
            (!first.starts_with('-')).then_some(first)
        };
        if let Some(target) = target {
            self.inspect(
                target,
                syntax,
                shell.map_or(RunMode::Other, RunMode::Interpreted),
                findings,
            );
        }
    }

    fn cwd(&self) -> Option<(&str, bool)> {
        if self.file.host == ANTIGRAVITY {
            return self.file.plugin.map(|plugin| (plugin, true));
        }
        if self.file.host == CURSOR {
            if let Some(plugin) = self.file.plugin {
                if !matches!(self.event, "stop" | "subagentStop") {
                    return Some((plugin, true));
                }
            } else if let Some(project) = self.file.project {
                return Some((project, false));
            }
        }
        None
    }

    fn resolve(&self, path: &str, syntax: Syntax) -> Option<ResolvedScript> {
        let plugin_names: &[&str] = match self.file.host {
            CLAUDE => &["CLAUDE_PLUGIN_ROOT"],
            // Codex documents `PLUGIN_ROOT` and keeps the Claude spelling as an alias.
            CODEX => &["PLUGIN_ROOT", "CLAUDE_PLUGIN_ROOT"],
            ANTIGRAVITY => &[],
            _ => &["CURSOR_PLUGIN_ROOT"],
        };
        let (base, bundled, tail) = if Path::new(path).is_absolute() {
            if self.file.ctx.virtual_assets.is_some() {
                return None;
            }
            let base = self.file.plugin.or(self.file.project)?;
            let absolute_base = self.file.ctx.root.join(base);
            (
                base,
                self.file.plugin.is_some(),
                Path::new(path).strip_prefix(absolute_base).ok()?.to_str()?,
            )
        } else if let Some(path) = plugin_names
            .iter()
            .find_map(|name| root_tail(path, name, syntax))
        {
            (self.file.plugin?, true, path)
        } else if let Some(path) = root_tail(path, "CLAUDE_PROJECT_DIR", syntax) {
            if self.file.host != CLAUDE {
                return None;
            }
            (self.file.project?, false, path)
        } else {
            let (root, bundled) = self.cwd()?;
            (root, bundled, path)
        };
        let dynamic = match syntax {
            Syntax::Literal => tail.contains("${"),
            Syntax::Posix | Syntax::PowerShell => {
                tail.contains(['$', '`', '*', '?', '[', ']', '{', '}', '~'])
            },
        };
        if tail.is_empty()
            || dynamic
            || tail.contains(['\n', '\r'])
            || tail.split('/').any(|part| part == "..")
        {
            return None;
        }
        let relative = normalize_from(base, tail)?;
        if excluded(self.file.ctx, &relative) {
            return None;
        }
        Some(ResolvedScript { relative, bundled })
    }

    fn inspect(&self, target: &str, syntax: Syntax, mode: RunMode, findings: &mut Vec<Finding>) {
        let Some(script) = self.resolve(target, syntax) else {
            return;
        };
        let mut visited = BTreeSet::new();
        self.read_script(&script, mode, &mut visited, findings);
    }

    fn read_script(
        &self,
        script: &ResolvedScript,
        mode: RunMode,
        visited: &mut BTreeSet<String>,
        findings: &mut Vec<Finding>,
    ) {
        if visited.len() >= 32 || !visited.insert(script.relative.clone()) {
            return;
        }
        let ctx = self.file.ctx;
        let (text, executable) = if let Some(assets) = &ctx.virtual_assets {
            if let Some(asset) = assets.get(&script.relative) {
                (asset.contents.clone(), asset.executable)
            } else {
                if script.bundled {
                    self.missing(script, findings);
                }
                return;
            }
        } else {
            let relative = Path::new(&script.relative);
            let metadata = match plain_metadata(&ctx.root, relative) {
                Ok(Some(metadata)) if metadata.is_file() => metadata,
                Ok(_) => {
                    self.missing(script, findings);
                    return;
                },
                Err(_) => return,
            };
            let text = (metadata.len() <= 1024 * 1024)
                .then(|| fs::read_to_string(ctx.root.join(relative)).ok())
                .flatten();
            (text, execute_mode(&metadata))
        };
        if matches!(mode, RunMode::Direct) && executable == Some(false) {
            let path = &script.relative;
            findings.push(
                self.file
                    .finding(
                        &WLH002,
                        self.subject,
                        format!("direct hook script `{path}` has no Unix execute bit"),
                    )
                    .with_related_path(path),
            );
        }
        let Some(text) = text else { return };
        if matches!(mode, RunMode::Interpreted(Shell::Posix))
            || (matches!(mode, RunMode::Direct) && posix_shebang(&text))
        {
            self.posix_text(&text, Some(&script.relative), findings);
            self.sourced(&text, visited, findings);
        } else if text
            .lines()
            .any(|line| emits_context(self.event, line.trim()))
        {
            self.warn(
                &WLH004,
                format!(
                    "script `{}` emits context that this compaction event does not inject",
                    script.relative
                ),
                findings,
            );
        }
    }

    fn missing(&self, script: &ResolvedScript, findings: &mut Vec<Finding>) {
        self.warn(
            &WLH002,
            format!("hook script `{}` is missing", script.relative),
            findings,
        );
    }

    fn sourced(&self, text: &str, visited: &mut BTreeSet<String>, findings: &mut Vec<Finding>) {
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some(words) = simple_words(line) else {
                break;
            };
            let [program, args @ ..] = words.as_slice() else {
                continue;
            };
            match (program.text.as_str(), args) {
                ("source" | ".", [target])
                    if !target.literal_dollar
                        && (target.text.starts_with('$') || target.text.contains('/')) =>
                {
                    if let Some(script) = self.resolve(&target.text, Syntax::Posix) {
                        self.read_script(
                            &script,
                            RunMode::Interpreted(Shell::Posix),
                            visited,
                            findings,
                        );
                    }
                    // Sourced code can change directory or shell state.
                    break;
                },
                ("set" | "export" | "true", _) => {},
                _ => break,
            }
        }
    }

    fn posix_text(&self, text: &str, path: Option<&str>, findings: &mut Vec<Finding>) {
        let mut pipefail = false;
        let mut reads_input = false;
        for (index, line) in text.lines().map(str::trim).enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let location = path.map_or_else(
                || "shell command".to_owned(),
                |path| format!("`{path}` line {}", index + 1),
            );
            if let Some(words) = simple_words(line) {
                if words.iter().any(|word| word.unquoted_root) {
                    self.warn(
                        &WLH003,
                        format!("{location} expands an unquoted hook root"),
                        findings,
                    );
                }
                if self.file.ctx.profiles.contains("authoring") && computed_path(&words) {
                    self.warn(
                        &WLH003,
                        format!("{location} computes a hook script path at runtime"),
                        findings,
                    );
                }
            }
            pipefail = pipefail_option(line).unwrap_or(pipefail);
            if pipefail && truncates_pipeline(line) {
                self.warn(&WLH004, format!("{location} truncates a pipeline under `pipefail` without handling its exit status"), findings);
            }
            if let Some(argument) = line.strip_prefix("eval ") {
                if (reads_input && argument.contains('$'))
                    || argument.contains("$(cat)")
                    || argument.contains("$(</dev/stdin)")
                {
                    self.warn(
                        &WLH004,
                        format!("{location} evaluates hook input as shell code"),
                        findings,
                    );
                }
            }
            reads_input |= line.starts_with("read ")
                || line.contains("=$(cat)")
                || line.contains("=$(</dev/stdin)");
            if unescaped_json(line) {
                self.warn(
                    &WLH004,
                    format!("{location} interpolates a shell variable into JSON without escaping"),
                    findings,
                );
            }
            if emits_context(self.event, line) {
                self.warn(&WLH004, format!("{location} emits `additionalContext`, which this compaction event does not inject"), findings);
            }
        }
    }
}

fn root_tail<'a>(value: &'a str, variable: &str, syntax: Syntax) -> Option<&'a str> {
    let prefix = match syntax {
        Syntax::Literal => &[format!("${{{variable}}}")][..],
        Syntax::Posix => &[format!("${{{variable}}}"), format!("${variable}")][..],
        Syntax::PowerShell => &[format!("$env:{variable}"), format!("${{env:{variable}}}")][..],
    };
    prefix
        .iter()
        .find_map(|prefix| value.strip_prefix(prefix)?.strip_prefix('/'))
}

#[cfg(unix)]
fn execute_mode(metadata: &fs::Metadata) -> Option<bool> {
    use std::os::unix::fs::PermissionsExt as _;
    Some(metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn execute_mode(_: &fs::Metadata) -> Option<bool> {
    None
}

fn posix_shebang(text: &str) -> bool {
    let Some(line) = text.lines().next().and_then(|line| line.strip_prefix("#!")) else {
        return false;
    };
    let mut words = line.split_ascii_whitespace();
    let name = words.next().and_then(|program| program.rsplit('/').next());
    let interpreter = match name {
        Some("env") => words.find(|word| *word != "-S"),
        name => name,
    };
    matches!(interpreter, Some("sh" | "bash" | "dash" | "ksh" | "zsh"))
}

#[derive(Default)]
struct Word {
    text: String,
    unquoted_root: bool,
    literal_dollar: bool,
}

fn starts_posix_expansion(value: &str, variable: &str) -> bool {
    if let Some(braced) = value.strip_prefix('{') {
        return braced
            .strip_prefix(variable)
            .is_some_and(|tail| tail.starts_with('}'));
    }
    value
        .strip_prefix(variable)
        .is_some_and(|tail| !tail.starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_'))
}

fn simple_words(line: &str) -> Option<Vec<Word>> {
    let mut words = Vec::new();
    let mut current = Word::default();
    let mut quote = None;
    let mut started = false;
    let mut characters = line.char_indices();
    while let Some((index, character)) = characters.next() {
        match (quote, character) {
            (None, '\'' | '"') => {
                quote = Some(character);
                started = true;
            },
            (Some(open), character) if open == character => quote = None,
            (None | Some('"'), '\\') => {
                let (_, escaped) = characters.next()?;
                current.literal_dollar |= escaped == '$';
                current.text.push(escaped);
                started = true;
            },
            (None, '#') if !started => break,
            (None, character) if character.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            },
            (None, '|' | '&' | ';' | '<' | '>' | '(' | ')' | '`') => return None,
            (None, '$') => {
                current.unquoted_root |= [
                    "CLAUDE_PROJECT_DIR",
                    "CLAUDE_PLUGIN_ROOT",
                    "CURSOR_PLUGIN_ROOT",
                    "PLUGIN_ROOT",
                ]
                .iter()
                .any(|variable| starts_posix_expansion(&line[index + 1..], variable));
                current.text.push('$');
                started = true;
            },
            (Some('\''), '$') => {
                current.literal_dollar = true;
                current.text.push('$');
            },
            (_, character) => {
                current.text.push(character);
                started = true;
            },
        }
    }
    if quote.is_some() {
        return None;
    }
    if started {
        words.push(current);
    }
    Some(words)
}

fn computed_path(words: &[Word]) -> bool {
    let Some((program, args)) = words.split_first() else {
        return false;
    };
    let candidate = match program.text.as_str() {
        "bash" | "sh" | "python" | "python3" | "node" | "source" | "." => args.first(),
        _ => Some(program),
    };
    candidate.is_some_and(|word| {
        !word.literal_dollar
            && (word.text.contains("$(") || word.text.contains('`'))
            && word
                .text
                .rsplit_once('/')
                .is_some_and(|(_, filename)| filename.contains('.'))
    })
}

fn pipefail_option(line: &str) -> Option<bool> {
    let mut words = line.split_ascii_whitespace();
    if words.next()? != "set" {
        return None;
    }
    let flag = words.next()?;
    let enabled = flag.starts_with('-');
    ((enabled || flag.starts_with('+')) && flag.ends_with('o') && words.next() == Some("pipefail"))
        .then_some(enabled)
}

fn truncates_pipeline(line: &str) -> bool {
    if line.contains("||")
        || line.contains("&&")
        || line.starts_with(['!', '(', '{'])
        || line.starts_with("if ")
        || line.starts_with("while ")
        || line.starts_with("until ")
    {
        return false;
    }
    let Some((producer, consumer)) = line.rsplit_once('|') else {
        return false;
    };
    let Some(producer) = simple_words(producer) else {
        return false;
    };
    let Some(consumer) = simple_words(consumer) else {
        return false;
    };
    producer.first().is_some_and(|word| {
        matches!(
            word.text.as_str(),
            "yes" | "cat" | "find" | "grep" | "rg" | "sort" | "seq" | "git"
        )
    }) && consumer
        .first()
        .is_some_and(|word| word.text == "head" || word.text == "/usr/bin/head")
}

fn unescaped_json(line: &str) -> bool {
    let Some(body) = line
        .strip_prefix("echo ")
        .or_else(|| line.strip_prefix("printf "))
    else {
        return false;
    };
    let Some(json) = body
        .strip_prefix("\"{\\\"")
        .and_then(|body| body.strip_suffix('"'))
    else {
        return false;
    };
    json.split_once("\\\"$").is_some_and(|(_, value)| {
        value
            .trim_start_matches('{')
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
    })
}

fn emits_context(event: &str, line: &str) -> bool {
    [
        "echo ",
        "printf ",
        "jq -n ",
        "console.log(",
        "Write-Output ",
    ]
    .iter()
    .any(|prefix| line.starts_with(prefix))
        && ineffective_context(event, line)
}

fn ineffective_context(event: &str, text: &str) -> bool {
    matches!(event, "PreCompact" | "PostCompact" | "preCompact")
        && (text.contains("\"additionalContext\"") || text.contains("\\\"additionalContext\\\""))
}
