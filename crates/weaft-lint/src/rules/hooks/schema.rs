//! Hook document structure: events, matchers, handlers and field types.

use crate::file_kind::FileKind;
use crate::finding::{Finding, Severity};
use crate::hosts::rules::WLH001;
use crate::hosts::{HookGrouping, hook_dialect};
use crate::paths::normalize_from;
use crate::rules::hooks::runner::Runner;
use crate::rules::hooks::{ANTIGRAVITY, CLAUDE, CLAUDE_EVENTS, CURSOR, CURSOR_EVENTS, HookFile};
use serde_json::{Map, Value};

impl HookFile<'_> {
    pub(crate) fn document(&self, findings: &mut Vec<Finding>) {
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

    pub(crate) fn handler(
        &self,
        value: &Value,
        event: &str,
        subject: &str,
        findings: &mut Vec<Finding>,
    ) {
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

    pub(crate) fn required_string(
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

    pub(crate) fn field_types(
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

pub(crate) type FieldType = (&'static str, fn(&Value) -> bool, &'static str);

pub(crate) fn string_map(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|values| values.values().all(Value::is_string))
}

pub(crate) fn string_array(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|values| values.iter().all(Value::is_string))
}

pub(crate) fn nonnegative_or_null(value: &Value) -> bool {
    value.is_null() || value.is_u64()
}
