//! Checks on one frontmatter mapping.

use crate::file_kind::FileKind;
use crate::finding::{Finding, Severity};
use crate::frontmatter::Frontmatter;
use crate::hosts::rules::{Rule, WLS011, WLS012};
use crate::rules::content::field_types::{FieldType, field_types};
use std::path::Path;
use yaml_serde::{Mapping, Value};

pub(crate) fn reported(
    rule: &'static Rule,
    path: &str,
    host: Option<&'static str>,
    line: Option<usize>,
    message: impl Into<String>,
) -> Finding {
    let mut finding = Finding::new(rule, Severity::Warning, path, message).at(line, None);
    if let Some(host) = host {
        finding = finding.for_host(host);
    }
    finding
}

pub(crate) struct FieldCheck<'a> {
    pub(crate) path: &'a str,
    pub(crate) host: Option<&'static str>,
    pub(crate) frontmatter: &'a Frontmatter,
    pub(crate) mapping: &'a Mapping,
}

impl FieldCheck<'_> {
    pub(crate) fn field(
        &self,
        rule: &'static Rule,
        key: &str,
        message: impl Into<String>,
    ) -> Finding {
        reported(
            rule,
            self.path,
            self.host,
            self.frontmatter.key_line(key),
            message,
        )
    }

    pub(crate) fn agent_name(&self, out: &mut Vec<Finding>) {
        if let Some(name) = self
            .mapping
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
        {
            if let Some(stem) = Path::new(self.path)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| *stem != name)
            {
                out.push(self.field(
                    &WLS012,
                    "name",
                    format!("Agent name `{name}` differs from filename stem `{stem}`"),
                ));
            }
        }
    }

    pub(crate) fn field_types(&self, kind: FileKind, out: &mut Vec<Finding>) {
        let fields = field_types(self.host, kind);
        for (key, expected) in fields {
            let Some(value) = self.mapping.get(key) else {
                continue;
            };
            let matches = expected.accepts(value)
                && (!matches!(expected, FieldType::PiList)
                    || self.pi_list_is_supported(key, value));
            if !matches {
                out.push(self.field(
                    &WLS011,
                    key,
                    format!("Frontmatter `{key}` expects {}", expected.label()),
                ));
            }
        }
    }

    fn pi_list_is_supported(&self, key: &str, value: &Value) -> bool {
        let mut lines = self.frontmatter.raw.lines();
        let Some(tail) = lines.find_map(|line| line.strip_prefix(key)?.strip_prefix(':')) else {
            return false;
        };
        let tail = tail.trim();
        if let Some(decoded) = value.as_str() {
            if tail.starts_with(['|', '>']) {
                return matches!(tail, "|" | "|-" | ">" | ">-");
            }
            let unquoted = ['\'', '"']
                .into_iter()
                .find_map(|quote| tail.strip_prefix(quote)?.strip_suffix(quote));
            return unquoted.unwrap_or(tail) == decoded;
        }
        if !tail.is_empty() {
            return false;
        }
        value.is_null()
            || lines
                .find(|line| {
                    let trimmed = line.trim_start();
                    !trimmed.is_empty() && !trimmed.starts_with('#')
                })
                .is_some_and(|line| line.starts_with(char::is_whitespace))
    }

    pub(crate) fn block_description(&self) -> bool {
        self.frontmatter
            .key_line("description")
            .and_then(|line| {
                self.frontmatter
                    .raw
                    .lines()
                    .nth(line - self.frontmatter.start_line)
            })
            .and_then(|line| line.split_once(':'))
            .is_some_and(|(_, value)| value.trim_start().starts_with(['|', '>']))
    }
}
