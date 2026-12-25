//! Authoring guideline checks.

mod prose;
mod structure;
pub(crate) use structure::authored_companions;

use crate::finding::Finding;
use crate::hosts::rules::{WLG001, WLG002, WLG003, WLG004, WLG005, WLG006, WLG007};
use crate::rules::content::CLAUDE;
use crate::rules::content::examples::{
    AGENT, CLAUDE_SKILLS, SKILL, VALID_AUTHORING, authoring_example, prompt, spec,
};
use crate::rules::content::fields::{FieldCheck, reported};
use crate::rules::tools::grammar::tool_entries;
use crate::spec::RuleSpec;
use yaml_serde::Value;

const AGENT_GUIDELINES: &str = "https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/AGENTS_GUIDELINES.md";

const SKILL_GUIDELINES: &str = "https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/SKILL_GUIDELINES.md";

const LISTING_CHARACTER_LIMIT: usize = 250;

pub(crate) const SPECS: &[RuleSpec] = &[
    spec!(
        WLG001,
        Convention,
        &[],
        AGENT_GUIDELINES,
        "Prompt prose uses all-caps emphasis outside quotations or code.",
        authoring_example(&[(SKILL, prompt!("", "The label is `MUST` or \"NEVER\"."))]),
        authoring_example(&[(SKILL, prompt!("", "You MUST review the files."))])
    ),
    spec!(
        WLG002,
        Convention,
        &[CLAUDE],
        AGENT_GUIDELINES,
        "A Claude agent relies on an implicit or broad tool, model, effort or turn contract.",
        authoring_example(&[(
            AGENT,
            prompt!(
                "tools: Read\nmodel: sonnet\neffort: medium\nmaxTurns: 8\n",
                "Review files."
            )
        )]),
        authoring_example(&[(
            AGENT,
            prompt!("tools: Agent\nmodel: inherit\n", "Review files.")
        )])
    ),
    spec!(
        WLG003,
        Convention,
        &[],
        SKILL_GUIDELINES,
        "A skill or agent description uses multiline block style, a transcript, or a first-person opening, or a skill listing exceeds 250 characters.",
        VALID_AUTHORING,
        authoring_example(&[(
            SKILL,
            "---\nname: review\ndescription: |\n  I review files.\n---\nReview files.\n"
        )])
    ),
    spec!(
        WLG004,
        Convention,
        &[],
        SKILL_GUIDELINES,
        "A literal AskUserQuestion header in a recognizable question snippet exceeds 12 characters.",
        authoring_example(&[(
            SKILL,
            prompt!(
                "",
                "Call AskUserQuestion.\n\n```json\n{\"questions\":[{\"header\":\"Review mode\",\"question\":\"Which mode?\"}]}\n```"
            )
        )]),
        authoring_example(&[(
            SKILL,
            prompt!(
                "",
                "Call AskUserQuestion.\n\n```json\n{\"questions\":[{\"header\":\"Choose a review mode\",\"question\":\"Which mode?\"}]}\n```"
            )
        )])
    ),
    spec!(
        WLG005,
        Convention,
        &[],
        SKILL_GUIDELINES,
        "A skill has a placeholder section or breaches a skill, phase or reference organization guideline.",
        VALID_AUTHORING,
        authoring_example(&[(
            SKILL,
            prompt!("", "Review files.\n\n## Verification\n\nN/A")
        )])
    ),
    spec!(
        WLG006,
        Convention,
        &[],
        AGENT_GUIDELINES,
        "Shipped prompt prose cites a guideline by rule or section number.",
        authoring_example(&[(SKILL, prompt!("", "Follow Step 19."))]),
        authoring_example(&[(SKILL, prompt!("", "Follow AGENTS_GUIDELINES.md §19."))])
    ),
    spec!(
        WLG007,
        Convention,
        &[CLAUDE],
        CLAUDE_SKILLS,
        "A Claude skill description contains angle brackets.",
        authoring_example(&[(
            SKILL,
            prompt!("argument-hint: '<files>'\n", "Review files.")
        )]),
        authoring_example(&[(
            SKILL,
            "---\nname: review\ndescription: 'Reviews <files>.'\n---\nReview files.\n"
        )])
    ),
];

impl FieldCheck<'_> {
    pub(crate) fn agent_contract(&self, required: &[&str], out: &mut Vec<Finding>) {
        let missing: Vec<_> = required
            .iter()
            .copied()
            .filter(|key| {
                self.mapping.get(key).is_none_or(|value| {
                    value.is_null() || value.as_str().is_some_and(|text| text.trim().is_empty())
                })
            })
            .collect();
        if !missing.is_empty() {
            out.push(reported(
                &WLG002,
                self.path,
                self.host,
                None,
                format!(
                    "Set an explicit Claude agent contract for: {}",
                    missing.join(", ")
                ),
            ));
        }
        if self.mapping.get("model").and_then(Value::as_str) == Some("inherit") {
            out.push(self.field(
                &WLG002,
                "model",
                "Pin the agent model instead of inheriting it",
            ));
        }
        if let Some(tools) = self.mapping.get("tools").and_then(tool_entries) {
            for tool in tools
                .into_iter()
                .filter(|tool| *tool == "Agent" || tool.starts_with("Task("))
            {
                out.push(self.field(
                    &WLG002,
                    "tools",
                    format!("Use a scoped `Agent(name)` entry in place of `{tool}`"),
                ));
            }
        }
    }

    pub(crate) fn description_guidelines(&self, skill: bool, out: &mut Vec<Finding>) {
        let Some(description) = self.mapping.get("description").and_then(Value::as_str) else {
            return;
        };
        let lower = description.trim_start().to_ascii_lowercase();
        let first_person = ["i ", "i'", "i’", "we ", "we'", "we’"]
            .into_iter()
            .any(|prefix| lower.starts_with(prefix));
        let transcript = lower.contains("<example>")
            || lower.contains("<example ")
            || (lower.contains("user:") && lower.contains("assistant:"))
            || (lower.contains("<user>") && lower.contains("<assistant>"));
        if self.block_description() || description.trim_end().contains('\n') {
            out.push(self.field(
                &WLG003,
                "description",
                "Use a one-line description for the listing",
            ));
        }
        if first_person || transcript {
            out.push(self.field(&WLG003, "description", "Describe what the prompt does in third person without embedding an example transcript"));
        }
        if skill {
            let when = self
                .mapping
                .get("when_to_use")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let length = description.trim().chars().count() + when.trim().chars().count();
            if length > LISTING_CHARACTER_LIMIT {
                out.push(self.field(&WLG003, "description", format!("Skill listing is {length} characters. The authoring guideline recommends {LISTING_CHARACTER_LIMIT} or fewer.")));
            }
        }
    }

    pub(crate) fn description_xml(&self, out: &mut Vec<Finding>) {
        if self
            .mapping
            .get("description")
            .and_then(Value::as_str)
            .is_some_and(|description| description.contains(['<', '>']))
        {
            out.push(self.field(&WLG007, "description", "Prefer plain text to angle brackets in the Claude skill description")
                .with_help("Claude Code can escape angle brackets in descriptions. Argument hints can still use them."));
        }
    }
}
