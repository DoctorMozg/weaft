//! Frontmatter field and host requirement checks on prompt files.

pub(crate) mod examples;
mod field_types;
pub(crate) mod fields;

use crate::context::{CheckedFile, Context};
use crate::discovery::{
    ANTIGRAVITY_AGENTS, ANTIGRAVITY_RULES, ANTIGRAVITY_SKILLS, PI_AGENTS, PI_SKILLS,
};
use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::frontmatter::Frontmatter;
use crate::hosts::rules::{WLC010, WLC011, WLS010, WLS011, WLS012, WLS014};
use crate::markdown::blocks::Markdown;
use crate::rules::budget::body;
use crate::rules::content::examples::{
    AGENT, CLAUDE_AGENTS, OPENCODE_AGENT, PLUGIN, PLUGIN_AGENT, PLUGIN_JSON, PLUGIN_SKILL, SKILL,
    VALID_AGENT, example, prompt, spec,
};
use crate::rules::content::fields::{FieldCheck, reported};
use crate::spec::RuleSpec;
use yaml_serde::{Mapping, Value};

pub(crate) const CLAUDE: &str = "claude-code";

pub(crate) const CURSOR: &str = "cursor";

pub(crate) const OPENCODE: &str = "opencode";

pub(crate) const ANTIGRAVITY: &str = "antigravity";

pub(crate) const PI: &str = "pi";

const FIELD_TYPE_SOURCES: &str = concat!(
    "[Claude Code](https://code.claude.com/docs/en/sub-agents), ",
    "[Antigravity rules](https://antigravity.google/docs/rules/), ",
    "[Antigravity subagents](https://antigravity.google/docs/subagents/), ",
    "[Pi skills](https://github.com/earendil-works/pi/blob/v1.7.0/packages/coding-agent/docs/skills.md), ",
    "[Pi subagents](https://github.com/nicobailon/pi-subagents/blob/v0.90.0/docs/agents.md)"
);

pub(crate) const SPECS: &[RuleSpec] = &[
    spec!(
        WLC010,
        Recommendation,
        &[CLAUDE],
        CLAUDE_AGENTS,
        "A Claude plugin subagent declares frontmatter Claude ignores for plugin agents.",
        example(&[
            (PLUGIN, PLUGIN_JSON),
            (AGENT, prompt!("permissionMode: default\n", "Review files."))
        ]),
        example(&[
            (PLUGIN, PLUGIN_JSON),
            (
                PLUGIN_AGENT,
                prompt!("permissionMode: default\n", "Review files.")
            )
        ])
    ),
    spec!(
        WLC011,
        Recommendation,
        &[OPENCODE],
        "https://opencode.ai/changelog/v1.1.1",
        "An OpenCode agent uses the legacy tools or maxSteps key.",
        example(&[(OPENCODE_AGENT, prompt!("steps: 4\n", "Review files."))]),
        example(&[(OPENCODE_AGENT, prompt!("maxSteps: 4\n", "Review files."))])
    ),
    spec!(
        WLS010,
        Recommendation,
        &[],
        "https://yaml.org/spec/1.2.2/#mapping",
        "A mapping repeats a key where an existing parse diagnostic does not already cover it.",
        example(&[
            (PLUGIN, PLUGIN_JSON),
            (
                PLUGIN_SKILL,
                prompt!("metadata: {author: First}\n", "Review files.")
            )
        ]),
        example(&[
            (PLUGIN, PLUGIN_JSON),
            (
                PLUGIN_SKILL,
                prompt!(
                    "metadata: {author: First, author: Second}\n",
                    "Review files."
                )
            )
        ])
    ),
    spec!(
        WLS011,
        Recommendation,
        &[CLAUDE, CURSOR, OPENCODE, ANTIGRAVITY, PI],
        FIELD_TYPE_SOURCES,
        "A documented frontmatter field has the wrong type or a verified out-of-range value. Antigravity rules also require a documented trigger and its associated fields. Antigravity and Pi agents require names and descriptions.",
        example(&[(
            AGENT,
            prompt!("background: false\nmaxTurns: 0\n", "Review files.")
        )]),
        example(&[(AGENT, prompt!("background: 'false'\n", "Review files."))])
    ),
    spec!(
        WLS012,
        Recommendation,
        &[CLAUDE, CURSOR],
        CLAUDE_AGENTS,
        "The declared native subagent name differs from its filename stem, or an authored agent has a different name under authoring.",
        VALID_AGENT,
        example(&[(".claude/agents/another.md", prompt!("", "Review files."))])
    ),
    spec!(
        WLS014,
        Recommendation,
        &[],
        "https://spec.commonmark.org/0.31.2/#fenced-code-blocks",
        "A Markdown code fence remains open when its container ends.",
        example(&[(SKILL, prompt!("", "~~~text\nSample.\n~~~"))]),
        example(&[(SKILL, prompt!("", "~~~text\nSample."))])
    ),
];

pub(crate) struct Content<'a> {
    pub(crate) ctx: &'a Context,
    pub(crate) file: &'a CheckedFile,
    pub(crate) markdown: Markdown<'a>,
}

impl Content<'_> {
    pub(crate) fn check_fields(
        &self,
        check: &FieldCheck<'_>,
        kind: FileKind,
        out: &mut Vec<Finding>,
    ) {
        let file = self.file;
        if kind == FileKind::ClaudeSubagent
            && check.host == Some(CLAUDE)
            && self.ctx.discovery.plugin_root(CLAUDE, &file.rel).is_some()
        {
            for key in ["hooks", "mcpServers", "permissionMode", "initialPrompt"] {
                if check.mapping.contains_key(key) {
                    out.push(check.field(
                        &WLC010,
                        key,
                        format!("Claude Code ignores `{key}` in a plugin subagent"),
                    ));
                }
            }
        }
        if file.kind == FileKind::OpencodeAgent && check.host == Some(OPENCODE) {
            for (key, replacement) in [
                (
                    "tools",
                    "`permission` in OpenCode V1 or `permissions` in V2",
                ),
                ("maxSteps", "`steps`"),
            ] {
                if check.mapping.contains_key(key) {
                    out.push(
                        check
                            .field(&WLC011, key, format!("OpenCode deprecates `{key}`"))
                            .with_help(format!(
                                "Use {replacement} for the installed host generation."
                            )),
                    );
                }
            }
        }
        check.field_types(kind, out);
        if matches!(check.host, Some(CLAUDE | CURSOR))
            && matches!(kind, FileKind::ClaudeSubagent | FileKind::CursorAgent)
        {
            check.agent_name(out);
        }
    }
}

impl<'a> Markdown<'a> {
    pub(crate) fn read(file: &'a CheckedFile) -> Self {
        let body = body(file);
        let initial_line = 1 + file.contents[..file.contents.len() - body.len()]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count();
        Self::read_body(body, initial_line)
    }
}

pub(crate) fn duplicate_findings(
    path: &str,
    host: Option<&'static str>,
    frontmatter: &Frontmatter,
) -> Vec<Finding> {
    frontmatter
        .duplicate_keys()
        .iter()
        .map(|key| {
            reported(
                &WLS010,
                path,
                host,
                key.line,
                format!("YAML mapping repeats key `{}`", key.path),
            )
            .at(key.line, key.column)
        })
        .collect()
}

pub(crate) fn is_skill(kind: FileKind) -> bool {
    matches!(
        kind,
        FileKind::ClaudeSkill | FileKind::OpencodeSkill | FileKind::AgentSkill | FileKind::PiSkill
    )
}

pub(crate) fn is_agent(kind: FileKind) -> bool {
    matches!(
        kind,
        FileKind::ClaudeSubagent
            | FileKind::CursorAgent
            | FileKind::OpencodeAgent
            | FileKind::AntigravityAgent
            | FileKind::PiAgent
    )
}

pub(crate) fn check_new_host_requirements(
    file: &CheckedFile,
    host: &'static str,
    kind: FileKind,
    out: &mut Vec<Finding>,
) {
    let mapping = file.frontmatter.as_ref().and_then(|fm| fm.mapping.as_ref());
    if host == ANTIGRAVITY && kind == FileKind::AntigravityRule {
        if let Some((key, message)) = rule_activation_issue(mapping) {
            out.push(host_field_issue(
                file,
                host,
                key,
                message,
                ANTIGRAVITY_RULES,
            ));
        }
        return;
    }
    let (required, source): (&[&str], _) = match (host, kind) {
        (ANTIGRAVITY, FileKind::AntigravityAgent) => (&["name", "description"], ANTIGRAVITY_AGENTS),
        (PI, FileKind::PiAgent) => (&["name", "description"], PI_AGENTS),
        (ANTIGRAVITY, FileKind::AgentSkill) => (&["description"], ANTIGRAVITY_SKILLS),
        (PI, FileKind::PiSkill | FileKind::AgentSkill) => (&["description"], PI_SKILLS),
        _ => return,
    };
    for key in required {
        if !has_text(mapping, key) {
            let message = format!("Frontmatter requires a nonempty string for `{key}`");
            out.push(host_field_issue(file, host, key, message, source));
        }
    }
}

fn rule_activation_issue(mapping: Option<&Mapping>) -> Option<(&'static str, &'static str)> {
    match mapping
        .and_then(|map| map.get("trigger"))
        .and_then(Value::as_str)
    {
        Some("always_on" | "manual") => None,
        Some("model_decision") => (!has_text(mapping, "description")).then_some((
            "description",
            "Antigravity `model_decision` rules need a nonempty description",
        )),
        Some("glob") => (!has_text(mapping, "globs") && !has_text(mapping, "glob")).then_some((
            "globs",
            "Antigravity `glob` rules need a string of file patterns in `globs` or `glob`",
        )),
        _ => Some((
            "trigger",
            "Antigravity rules need a `trigger` of `always_on`, `model_decision`, `glob`, or `manual`",
        )),
    }
}

fn has_text(mapping: Option<&Mapping>, key: &str) -> bool {
    mapping
        .and_then(|map| map.get(key))
        .and_then(Value::as_str)
        .is_some_and(|text| !text.trim().is_empty())
}

fn host_field_issue(
    file: &CheckedFile,
    host: &'static str,
    key: &str,
    message: impl Into<String>,
    source: &str,
) -> Finding {
    let line = file.frontmatter.as_ref().and_then(|fm| fm.key_line(key));
    reported(&WLS011, &file.rel, Some(host), line, message).with_help(format!("Source {source}"))
}
