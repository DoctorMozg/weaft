//! Claude Code hook handlers.

use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::hosts::rules::WLH004;
use crate::rules::hooks::HookFile;
use crate::rules::hooks::fields::{string_array, string_map};
use crate::rules::hooks::runner::Runner;
use crate::rules::hooks::shell::ineffective_context;
use serde_json::{Map, Value};

impl HookFile<'_> {
    pub(super) fn claude_handler(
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
