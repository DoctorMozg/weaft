//! Handler translation: source handler fields to one destination event's fields (rules 4, 7-9).

use super::report::{Report, Site};
use weaft_core::hooks::JsonValue;
use weaft_hosts::hooks::{CLAUDE_CODE_HOOKS, HookDialect, HookEventRule, HookTimeout};
use weaft_hosts::ordered_json::pointer_push;

pub(super) type Fields = Vec<(String, JsonValue)>;

/// Handler keys that only change presentation, so leaving them out cannot change behavior.
/// `once` is not one: it limits how often a handler runs.
const COSMETIC_KEYS: [&str; 1] = ["statusMessage"];
const PLUGIN_ROOT_TOKEN: &str = "CLAUDE_PLUGIN_ROOT";

pub(super) struct HandlerRules<'a> {
    pub dialect: &'a HookDialect,
    pub host: &'static str,
}

impl HandlerRules<'_> {
    /// Translate a source handler's fields for `rule` (rules 7-9). `None` after an error.
    pub(super) fn fields(
        &self,
        report: &mut Report<'_>,
        site: &Site<'_, '_>,
        rule: &HookEventRule,
    ) -> Option<Fields> {
        let handler = site.handler;
        let errors_before = report.errors.len();
        let handler_type = handler.handler_type();
        if !self.dialect.handler_types.contains(&handler_type) {
            report.error(
                &pointer_push(&site.pointer, "type"),
                format!(
                    "handler type `{handler_type}` is not supported on {}",
                    self.host
                ),
            );
        }
        let mut fields = Fields::new();
        for (key, value) in &handler.fields {
            let pointer = pointer_push(&site.pointer, key);
            if self.dialect.handler_fields.contains(&key.as_str()) {
                let value = match (key.as_str(), value) {
                    ("command", JsonValue::String(command)) => {
                        JsonValue::String(self.command(report, command, &pointer)?)
                    },
                    _ => value.clone(),
                };
                fields.push((key.clone(), value));
            } else if COSMETIC_KEYS.contains(&key.as_str()) {
                report.omitted_cosmetic(pointer, key.clone());
            } else {
                report.error(
                    &pointer,
                    format!(
                        "`{key}` is an execution control {} does not verify; drop or route this handler",
                        self.host
                    ),
                );
            }
        }
        if handler.get("timeout").is_none() {
            if let Some(timeout) = self.carried_timeout(report, site, rule) {
                fields.push(("timeout".to_owned(), timeout));
            }
        }
        (report.errors.len() == errors_before).then_some(fields)
    }

    /// The source default timeout made explicit when the destination default differs (rule 8).
    fn carried_timeout(
        &self,
        report: &mut Report<'_>,
        site: &Site<'_, '_>,
        rule: &HookEventRule,
    ) -> Option<JsonValue> {
        // An event Claude does not document has no source default to preserve.
        let source = CLAUDE_CODE_HOOKS.event(site.event)?.timeout;
        if let (HookTimeout::Seconds(from), HookTimeout::Seconds(to)) = (source, rule.timeout) {
            return (from != to).then(|| JsonValue::Number(from.to_string()));
        }
        report.error(
            &site.pointer,
            format!(
                "`{}` to `{}` on {} has a constrained default timeout; set an explicit `timeout`",
                site.event, rule.name, self.host
            ),
        );
        None
    }

    /// Rewrite a leading plugin-root prefix (rule 9). `None` after an error.
    fn command(&self, report: &mut Report<'_>, command: &str, pointer: &str) -> Option<String> {
        let rewritten = self
            .dialect
            .command_root
            .iter()
            .find_map(|(prefix, to)| {
                command
                    .strip_prefix(prefix)
                    .map(|rest| format!("{to}{rest}"))
            })
            .unwrap_or_else(|| command.to_owned());
        if !self.dialect.command_root.is_empty() && rewritten.contains(PLUGIN_ROOT_TOKEN) {
            report.error(
                pointer,
                format!(
                    "only a leading ${{{PLUGIN_ROOT_TOKEN}}} can be rewritten for {}",
                    self.host
                ),
            );
            return None;
        }
        Some(rewritten)
    }

    /// A replacement handler is native to the host; check its keys, type and command (rule 4).
    pub(super) fn check_replacement(
        &self,
        report: &mut Report<'_>,
        handler: &Fields,
        pointer: &str,
    ) -> bool {
        let errors_before = report.errors.len();
        let get = |key: &str| handler.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        for (key, _) in handler {
            if !self.dialect.handler_fields.contains(&key.as_str()) {
                report.error(
                    pointer,
                    format!("replacement key `{key}` is not a {} handler key", self.host),
                );
            }
        }
        let handler_type = match get("type") {
            Some(JsonValue::String(t)) => Some(t.as_str()),
            Some(_) => None,
            None => self.dialect.default_handler_type,
        };
        match handler_type {
            Some(t) if self.dialect.handler_types.contains(&t) => {
                let command_ok =
                    matches!(get("command"), Some(JsonValue::String(c)) if !c.trim().is_empty());
                if t == "command" && !command_ok {
                    report.error(
                        pointer,
                        "a replacement `command` handler needs a nonblank `command`",
                    );
                } else if let Some(JsonValue::String(c)) = get("command") {
                    if !self.dialect.command_root.is_empty() && c.contains(PLUGIN_ROOT_TOKEN) {
                        report.error(
                            pointer,
                            format!(
                                "a native {} command cannot use ${{{PLUGIN_ROOT_TOKEN}}}",
                                self.host
                            ),
                        );
                    }
                }
            },
            _ => report.error(
                pointer,
                format!(
                    "the replacement handler needs a `type` supported on {}",
                    self.host
                ),
            ),
        }
        report.errors.len() == errors_before
    }
}

#[cfg(test)]
#[path = "handler_tests.rs"]
mod tests;
