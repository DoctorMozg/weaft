//! Authoring guideline checks on prose lines and `AskUserQuestion` snippets.

use crate::finding::Finding;
use crate::hosts::rules::{WLG001, WLG004, WLG006};
use crate::markdown::blocks::Snippet;
use crate::markdown::inline::inline_text;
use crate::rules::content::fields::reported;
use crate::rules::content::{Content, is_agent, is_skill};
use crate::rules::tools::instructions::literal_instructions;
use yaml_serde::Value;

const EMPHASIS: &[&str] = &[
    "MUST",
    "ALWAYS",
    "NEVER",
    "IMPORTANT",
    "NOT",
    "ONLY",
    "ANY",
    "EVERY",
];

const HEADER_CHARACTER_LIMIT: usize = 12;

impl Content<'_> {
    pub(crate) fn check_prose_guidelines(
        &self,
        host: Option<&'static str>,
        out: &mut Vec<Finding>,
    ) {
        if !is_skill(self.file.kind) && !is_agent(self.file.kind) {
            return;
        }
        for line in &self.markdown.prose {
            let prose = inline_text(&line.text, false);
            if let Some(word) = emphasis(&prose) {
                out.push(reported(
                    &WLG001,
                    &self.file.rel,
                    host,
                    Some(line.number),
                    format!("Write the emphatic word `{word}` in lowercase"),
                ));
            }
            if numbered_citation(&prose) {
                out.push(reported(
                    &WLG006,
                    &self.file.rel,
                    host,
                    Some(line.number),
                    "Refer to the author's guideline by section title instead of a number",
                ));
            }
        }
        self.ask_headers(host, out);
        if is_skill(self.file.kind) {
            self.skill_structure(host, out);
        }
    }

    fn ask_headers(&self, host: Option<&'static str>, out: &mut Vec<Finding>) {
        for snippet in &self.markdown.snippets {
            let Some(value) = self.question_payload(snippet) else {
                continue;
            };
            let payload = value
                .get("arguments")
                .or_else(|| value.get("input"))
                .unwrap_or(&value);
            let Some(questions) = payload.get("questions").and_then(Value::as_sequence) else {
                continue;
            };
            for header in questions.iter().filter_map(|question| {
                question.get("question")?.as_str()?;
                question.get("header")?.as_str()
            }) {
                let length = header.chars().count();
                if length > HEADER_CHARACTER_LIMIT
                    && !header.contains(['<', '>', '{', '}', '$', '%'])
                {
                    out.push(reported(&WLG004, &self.file.rel, host, Some(snippet.start),
                        format!("AskUserQuestion header `{header}` is {length} characters. Use {HEADER_CHARACTER_LIMIT} or fewer.")));
                }
            }
        }
    }

    fn question_payload(&self, snippet: &Snippet) -> Option<Value> {
        if snippet.quoted {
            return None;
        }
        let source = snippet.source.trim();
        if let Some(payload) = source
            .strip_prefix("AskUserQuestion(")
            .and_then(|call| call.trim_end_matches(';').strip_suffix(')'))
        {
            return yaml_serde::from_str(payload).ok();
        }
        if !matches!(snippet.language.as_str(), "" | "json" | "yaml" | "yml") {
            return None;
        }
        let value: Value = yaml_serde::from_str(source).ok()?;
        let introduced = self
            .markdown
            .prose
            .iter()
            .rev()
            .filter(|line| line.number < snippet.start)
            .take_while(|line| snippet.start - line.number < 6)
            .find(|line| !line.text.trim().is_empty())
            .is_some_and(|line| {
                literal_instructions(&inline_text(&line.text, true))
                    .any(|tool| tool == "AskUserQuestion")
            });
        let named = ["tool", "name", "tool_name"]
            .into_iter()
            .any(|key| value.get(key).and_then(Value::as_str) == Some("AskUserQuestion"));
        (introduced || named).then_some(value)
    }
}

pub(crate) fn emphasis(prose: &str) -> Option<&str> {
    let named = [
        "When NOT to use",
        "When NOT to Use",
        "NOT FOUND",
        "Logical NOT",
    ];
    for (index, word) in prose.match_indices(|c: char| c.is_ascii_uppercase()) {
        if prose[..index].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_')) {
            continue;
        }
        let token = prose[index..]
            .split(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_'))
            .next()
            .unwrap_or(word);
        if EMPHASIS.contains(&token)
            && !named.iter().any(|label| {
                prose
                    .match_indices(label)
                    .any(|(start, _)| (start..start + label.len()).contains(&index))
            })
        {
            return Some(token);
        }
    }
    None
}

fn numbered_citation(prose: &str) -> bool {
    let lower = prose.to_ascii_lowercase();
    let references_guideline = [
        "agents_guidelines",
        "skill_guidelines",
        "hooks_guidelines",
        "_guidelines.md",
        "state_schema.md",
        "agent guidelines",
        "skill guidelines",
        "hook guidelines",
        "authoring guidelines",
    ]
    .iter()
    .any(|guideline| lower.contains(guideline));
    references_guideline
        && ["§", "section", "rule"].iter().any(|prefix| {
            lower.match_indices(prefix).any(|(index, _)| {
                let suffix = lower[index + prefix.len()..]
                    .trim_start_matches(|c: char| c.is_whitespace() || c == '#');
                suffix.starts_with(|c: char| c.is_ascii_digit())
            })
        })
}
