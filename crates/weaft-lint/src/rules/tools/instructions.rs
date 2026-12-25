//! Checks of tool grants against prose instructions and settings.

use crate::context::CheckedFile;
use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::hosts::CLAUDE;
use crate::hosts::rules::{WLC012, WLC013, WLC014};
use crate::markdown::inline::inline_text;
use crate::rules::content::Content;
use crate::rules::content::fields::{FieldCheck, reported};
use crate::rules::tools::grammar::{
    BUILTINS, DISPATCH_FILTER, broad_bash, broad_bash_message, is_builtin_or_mcp, is_mcp,
    literal_tool_list, matches_tool, similar_tool, tool_base, tool_entries,
};
use std::collections::BTreeSet;
use yaml_serde::Value;

pub(crate) fn settings_bash_grants(file: &CheckedFile, findings: &mut Vec<Finding>) {
    let Ok(settings) = serde_json::from_str::<serde_json::Value>(&file.contents) else {
        return;
    };
    let Some(rules) = settings
        .pointer("/permissions/allow")
        .and_then(serde_json::Value::as_array)
    else {
        return;
    };
    for grant in rules
        .iter()
        .filter_map(serde_json::Value::as_str)
        .filter(|grant| broad_bash(grant))
    {
        findings.push(bash_scope(reported(
            &WLC014,
            &file.rel,
            Some(CLAUDE),
            None,
            broad_bash_message(grant),
        )));
    }
}

fn bash_scope(finding: Finding) -> Finding {
    finding.with_help("Grant the intended command and its argument boundary. An interpreter wildcard can execute arbitrary commands.")
}

pub(crate) fn literal_instructions(line: &str) -> impl Iterator<Item = &str> {
    let tokens: Vec<_> = line
        .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
        .filter(|token| !token.is_empty())
        .collect();
    (0..tokens.len()).filter_map(move |index| {
        let tool = tokens[index];
        if !is_builtin_or_mcp(tool) {
            return None;
        }
        let preceding = &tokens[..index];
        let following = &tokens[index + 1..];
        let verb = match preceding {
            [.., verb, the] if the.eq_ignore_ascii_case("the") => verb,
            [.., verb] => verb,
            [] => return None,
        };
        let instruction = preceding.iter().all(|word| {
            !matches!(
                word.to_ascii_lowercase().as_str(),
                "avoid"
                    | "example"
                    | "never"
                    | "not"
                    | "or"
                    | "can"
                    | "could"
                    | "may"
                    | "might"
                    | "whether"
            )
        }) && (verb.eq_ignore_ascii_case("call")
            || verb.eq_ignore_ascii_case("invoke")
            || (verb.eq_ignore_ascii_case("use")
                && (is_mcp(tool)
                    || tool == "AskUserQuestion"
                    || following
                        .first()
                        .is_some_and(|word| matches!(*word, "tool" | "to" | "with")))));
        instruction.then_some(tool)
    })
}

impl Content<'_> {
    pub(crate) fn claude_tools(
        &self,
        fields: &FieldCheck<'_>,
        agent: bool,
        authoring: bool,
        out: &mut Vec<Finding>,
    ) {
        let (positive, negative) = if agent {
            ("tools", "disallowedTools")
        } else {
            ("allowed-tools", "disallowed-tools")
        };
        let allow = fields.mapping.get(positive).and_then(tool_entries);
        let deny = fields.mapping.get(negative).and_then(tool_entries);
        if let Some(entries) = &allow {
            self.claude_grants(fields, positive, entries, out);
        }
        let allow = allow.filter(|items| literal_tool_list(items));
        let allow_is_known = fields.mapping.get(positive).is_none() || allow.is_some();
        let mut seen = BTreeSet::new();
        for line in &self.markdown.prose {
            let prose = inline_text(&line.text, true);
            for tool in literal_instructions(&prose) {
                let denied = deny
                    .as_ref()
                    .is_some_and(|items| items.iter().any(|item| matches_tool(item, tool, true)));
                let granted = allow
                    .as_ref()
                    .is_some_and(|items| items.iter().any(|item| matches_tool(item, tool, false)));
                let message = if denied {
                    format!("Instruction calls `{tool}`, which `{negative}` excludes")
                } else if agent && allow.is_some() && !granted {
                    format!(
                        "Instruction calls `{tool}`, which the subagent's `{positive}` list does not grant"
                    )
                } else if !agent
                    && authoring
                    && allow_is_known
                    && !granted
                    && (tool == "AskUserQuestion" || is_mcp(tool))
                {
                    format!(
                        "Instruction calls `{tool}` without skill pre-approval in `allowed-tools`"
                    )
                } else {
                    continue;
                };
                if seen.insert(tool.to_owned()) {
                    out.push(reported(
                        &WLC013,
                        &self.file.rel,
                        Some(CLAUDE),
                        Some(line.number),
                        message,
                    ));
                }
            }
        }
    }

    fn claude_grants(
        &self,
        fields: &FieldCheck<'_>,
        key: &str,
        entries: &[&str],
        out: &mut Vec<Finding>,
    ) {
        let agent = key == "tools";
        let dispatched = agent && !self.is_main_session_agent(fields);
        for entry in entries {
            if broad_bash(entry) {
                out.push(bash_scope(fields.field(
                    &WLC014,
                    key,
                    broad_bash_message(entry),
                )));
            }
            if agent {
                check_agent_tool(fields, entry, dispatched, out);
            }
        }
    }

    fn is_main_session_agent(&self, fields: &FieldCheck<'_>) -> bool {
        if self
            .ctx
            .discovery
            .plugin_root(CLAUDE, &self.file.rel)
            .is_some()
        {
            return false;
        }
        if fields
            .mapping
            .get("initialPrompt")
            .and_then(Value::as_str)
            .is_some()
        {
            return true;
        }
        let Some(name) = fields.mapping.get("name").and_then(Value::as_str) else {
            return false;
        };
        let project = self
            .file
            .rel
            .rsplit_once(".claude/agents/")
            .map_or("", |(project, _)| project);
        self.ctx
            .files
            .iter()
            .filter(|file| {
                file.kind == FileKind::HostSettings
                    && (file.rel == format!("{project}.claude/settings.json")
                        || file.rel == format!("{project}.claude/settings.local.json"))
            })
            .any(|file| {
                serde_json::from_str::<serde_json::Value>(&file.contents).is_ok_and(|document| {
                    document.get("agent").and_then(serde_json::Value::as_str) == Some(name)
                })
            })
    }
}

fn check_agent_tool(
    fields: &FieldCheck<'_>,
    entry: &str,
    dispatched: bool,
    out: &mut Vec<Finding>,
) {
    let name = tool_base(entry);
    if dispatched && DISPATCH_FILTER.contains(&name) {
        out.push(fields.field(
            &WLC012,
            "tools",
            format!("`{name}` is filtered when Claude Code dispatches a custom subagent"),
        ));
    } else if !is_builtin_or_mcp(name) && !name.starts_with("mcp__") && name.len() >= 4 {
        let mut matches = BUILTINS.iter().filter(|tool| similar_tool(name, tool));
        if let Some(expected) = matches.next() {
            if matches.next().is_none() {
                out.push(fields.field(
                    &WLC012,
                    "tools",
                    format!("`{name}` resembles Claude Code's `{expected}` tool"),
                ));
            }
        }
    }
}
