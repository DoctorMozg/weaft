//! Scope-aware frontmatter, Markdown and authoring checks.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;

use yaml_serde::{Mapping, Value};

use super::budget::body;
use crate::config::AUTHORING;
use crate::context::{CheckedFile, Context};
use crate::discovery::{
    ANTIGRAVITY_AGENTS, ANTIGRAVITY_RULES, ANTIGRAVITY_SKILLS, FileKind, PI_AGENTS, PI_SKILLS,
};
use crate::finding::{Finding, Severity};
use crate::frontmatter::{self, Frontmatter};
use crate::hosts::ArtifactKind;
use crate::hosts::rules::{
    Rule, WLC010, WLC011, WLC012, WLC013, WLC014, WLG001, WLG002, WLG003, WLG004, WLG005, WLG006,
    WLG007, WLS010, WLS011, WLS012, WLS014, WLX006,
};
use crate::spec::{Basis, Example, RuleSpec};

const CLAUDE: &str = "claude-code";
const CURSOR: &str = "cursor";
const OPENCODE: &str = "opencode";
const ANTIGRAVITY: &str = "antigravity";
const PI: &str = "pi";
const CLAUDE_AGENTS: &str = "https://code.claude.com/docs/en/sub-agents";
const CLAUDE_SKILLS: &str = "https://code.claude.com/docs/en/skills";
const FIELD_TYPE_SOURCES: &str = concat!(
    "[Claude Code](https://code.claude.com/docs/en/sub-agents), ",
    "[Antigravity rules](https://antigravity.google/docs/rules/), ",
    "[Antigravity subagents](https://antigravity.google/docs/subagents/), ",
    "[Pi skills](https://github.com/earendil-works/pi/blob/v1.7.0/packages/coding-agent/docs/skills.md), ",
    "[Pi subagents](https://github.com/nicobailon/pi-subagents/blob/v0.90.0/docs/agents.md)"
);
const AGENT_GUIDELINES: &str = "https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/AGENTS_GUIDELINES.md";
const SKILL_GUIDELINES: &str = "https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/SKILL_GUIDELINES.md";
const CHECKED_ON: &str = "2026-12-13";
const AGENT: &str = ".claude/agents/review.md";
const SKILL: &str = ".claude/skills/review/SKILL.md";
const OPENCODE_AGENT: &str = ".opencode/agents/review.md";
const PLUGIN: &str = "plugins/review/.claude-plugin/plugin.json";
const PLUGIN_AGENT: &str = "plugins/review/agents/review.md";
const PLUGIN_SKILL: &str = "plugins/review/skills/review/SKILL.md";
const PLUGIN_JSON: &str = r#"{"name":"review"}"#;
const AUTHORING_CONFIG: &str = "version = 1\nprofiles = [\"authoring\"]\n";

macro_rules! prompt {
    ($fields:literal, $body:literal) => {
        concat!(
            "---\nname: review\ndescription: Reviews files.\n",
            $fields,
            "---\n",
            $body,
            "\n"
        )
    };
}

const fn example(files: &'static [(&'static str, &'static str)]) -> Example {
    Example { files, config: "" }
}

const fn authoring_example(files: &'static [(&'static str, &'static str)]) -> Example {
    Example {
        files,
        config: AUTHORING_CONFIG,
    }
}

const VALID_AGENT: Example = example(&[(AGENT, prompt!("tools: Read\n", "Review the files."))]);
const VALID_AUTHORING: Example = authoring_example(&[(SKILL, prompt!("", "Review the files."))]);

macro_rules! spec {
    ($rule:ident, $basis:ident, $hosts:expr, $source:expr, $trigger:literal, $pass:expr, $fail:expr) => {
        RuleSpec {
            rule: &$rule,
            basis: Basis::$basis,
            default: Severity::Warning,
            trigger: $trigger,
            hosts: $hosts,
            source: $source,
            checked_on: CHECKED_ON,
            counterparts: &[],
            pass: $pass,
            fail: $fail,
        }
    };
}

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
        WLC012,
        Heuristic,
        &[CLAUDE],
        CLAUDE_AGENTS,
        "A Claude subagent lists a tool excluded from dispatched agents or a probable built-in typo.",
        VALID_AGENT,
        example(&[(AGENT, prompt!("tools: [Read, Grepp]\n", "Review files."))])
    ),
    spec!(
        WLC013,
        Recommendation,
        &[CLAUDE],
        CLAUDE_AGENTS,
        "A Claude prompt explicitly calls a tool excluded by its local tool list or lacks a relevant skill pre-approval under authoring.",
        VALID_AGENT,
        example(&[(
            AGENT,
            prompt!("tools: Read\n", "Call the Edit tool to update the report.")
        )])
    ),
    spec!(
        WLC014,
        Heuristic,
        &[CLAUDE],
        "https://code.claude.com/docs/en/permissions#bash",
        "A positive Claude grant names unrestricted Bash, an interpreter wildcard, or a broad binary prefix.",
        example(&[(
            SKILL,
            prompt!("allowed-tools: Bash(git status:*)\n", "Review files.")
        )]),
        example(&[(SKILL, prompt!("allowed-tools: Bash\n", "Review files."))])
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
    spec!(
        WLX006,
        Recommendation,
        &[],
        "https://spec.commonmark.org/0.31.2/#link-destination",
        "A literal Markdown link or root-relative artifact reference is absent or escapes its known root.",
        example(&[(SKILL, prompt!("", "See [notes](#notes)."))]),
        example(&[(SKILL, prompt!("", "See [notes](./references/missing.md)."))])
    ),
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

pub(crate) fn check(ctx: &Context, findings: &mut Vec<Finding>) {
    for file in &ctx.files {
        if file.kind.is_json() {
            if file.kind == FileKind::HostSettings && ctx.host_reads(CLAUDE, file) {
                settings_bash_grants(file, findings);
            }
            continue;
        }
        let markdown = Markdown::read(file);
        let view = Content {
            ctx,
            file,
            markdown,
        };
        view.check(findings);
    }
    if let Some(assets) = &ctx.virtual_assets {
        for (path, asset) in assets {
            let Some(contents) = &asset.contents else {
                continue;
            };
            if !ctx.virtual_paths.contains(path)
                || Path::new(path).extension().is_none_or(|ext| ext != "md")
                || ctx.discovery.classify(path).is_some()
            {
                continue;
            }
            for &host in &ctx.hosts {
                let Some(root) = ctx.discovery.plugin_root(host, path) else {
                    continue;
                };
                let Ok(relative) = Path::new(path).strip_prefix(root) else {
                    continue;
                };
                if relative.starts_with("shared") || relative.starts_with("references") {
                    PathCheck {
                        ctx,
                        path,
                        skill: false,
                    }
                    .check(
                        Some(host),
                        &Markdown::read_body(contents, 1).prose,
                        findings,
                    );
                }
            }
        }
    }
}

struct Content<'a> {
    ctx: &'a Context,
    file: &'a CheckedFile,
    markdown: Markdown<'a>,
}

impl Content<'_> {
    fn check(&self, out: &mut Vec<Finding>) {
        let file = self.file;
        let host = file.entry.and_then(|entry| {
            entry
                .primary
                .into_iter()
                .chain(entry.readers.iter().map(|reader| reader.host))
                .find(|host| self.ctx.host_reads(host, file))
        });
        for line in &self.markdown.unclosed {
            out.push(reported(&WLS014, &file.rel, host, Some(*line),
                "Code fence remains open through the end of its Markdown container")
                .with_help("Close it with a fence using the same delimiter and at least the opening length so later content is prose."));
        }
        PathCheck {
            ctx: self.ctx,
            path: &file.rel,
            skill: is_skill(file.kind),
        }
        .check(host, &self.markdown.prose, out);
        let authoring = self.ctx.profiles.contains(AUTHORING);
        if authoring {
            self.check_prose_guidelines(host, out);
        }
        self.check_host_fields(authoring, out);
        let Some(frontmatter) = &file.frontmatter else {
            return;
        };
        let Some(mapping) = &frontmatter.mapping else {
            if file.reported_kind != FileKind::Prompt
                && self
                    .ctx
                    .discovery
                    .classify(&file.rel)
                    .is_some_and(|entry| entry.automatic)
            {
                out.extend(duplicate_findings(&file.rel, host, frontmatter));
            }
            return;
        };
        if authoring && (is_skill(file.kind) || is_agent(file.kind)) {
            FieldCheck {
                path: &file.rel,
                host,
                frontmatter,
                mapping,
            }
            .description_guidelines(is_skill(file.kind), out);
        }
    }

    fn check_host_fields(&self, authoring: bool, out: &mut Vec<Finding>) {
        let file = self.file;
        let frontmatter = file.frontmatter.as_ref();
        let alternates = self
            .ctx
            .discovery
            .additional_target_layouts(&file.rel, file.kind);
        for host in [CLAUDE, CURSOR, OPENCODE, ANTIGRAVITY, PI] {
            let kind = alternates
                .clone()
                .find_map(|(reader, kind)| {
                    (reader == host && self.ctx.hosts.contains(host)).then_some(kind)
                })
                .or_else(|| {
                    self.ctx
                        .host_reads(host, file)
                        .then(|| host_file_kind(host, file.kind))
                });
            let Some(kind) = kind else {
                continue;
            };
            if matches!(host, ANTIGRAVITY | PI) && frontmatter.is_none_or(|fm| fm.error.is_none()) {
                check_new_host_requirements(file, host, kind, out);
            }
            if let Some((frontmatter, mapping)) =
                frontmatter.and_then(|fm| Some((fm, fm.mapping.as_ref()?)))
            {
                let check = FieldCheck {
                    path: &file.rel,
                    host: Some(host),
                    frontmatter,
                    mapping,
                };
                self.check_fields(&check, kind, out);
                if host == CLAUDE {
                    self.check_claude_fields(&check, kind, authoring, out);
                }
            }
        }
    }

    fn check_claude_fields(
        &self,
        check: &FieldCheck<'_>,
        kind: FileKind,
        authoring: bool,
        out: &mut Vec<Finding>,
    ) {
        if kind == FileKind::ClaudeSubagent {
            if authoring {
                let fields: &[&str] = if self.ctx.virtual_assets.is_some() {
                    &["tools", "model"]
                } else {
                    &["tools", "model", "effort", "maxTurns"]
                };
                check.agent_contract(fields, out);
            }
            self.claude_tools(check, true, authoring, out);
        }
        if is_skill(kind) || kind == FileKind::ClaudeCommand {
            self.claude_tools(check, false, authoring, out);
            if authoring && is_skill(kind) {
                check.description_xml(out);
            }
        }
    }

    fn check_fields(&self, check: &FieldCheck<'_>, kind: FileKind, out: &mut Vec<Finding>) {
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

pub(crate) fn authored(
    path: &str,
    contents: &str,
    kind: ArtifactKind,
    authoring: bool,
) -> Vec<Finding> {
    let Some(frontmatter) = frontmatter::parse(contents) else {
        return Vec::new();
    };
    let Some(mapping) = &frontmatter.mapping else {
        return duplicate_findings(path, None, &frontmatter);
    };
    let mut out = Vec::new();
    if authoring && matches!(kind, ArtifactKind::Skill | ArtifactKind::Subagent) {
        let check = FieldCheck {
            path,
            host: None,
            frontmatter: &frontmatter,
            mapping,
        };
        if kind == ArtifactKind::Subagent {
            check.agent_name(&mut out);
        }
        if let Some(description) = mapping.get("description").and_then(Value::as_str) {
            if !description.contains('\n') && check.block_description() {
                out.push(check.field(
                    &WLG003,
                    "description",
                    "Use a one-line description for the listing",
                ));
            }
        }
    }
    out
}

fn duplicate_findings(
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

fn is_skill(kind: FileKind) -> bool {
    matches!(
        kind,
        FileKind::ClaudeSkill | FileKind::OpencodeSkill | FileKind::AgentSkill | FileKind::PiSkill
    )
}

fn is_agent(kind: FileKind) -> bool {
    matches!(
        kind,
        FileKind::ClaudeSubagent
            | FileKind::CursorAgent
            | FileKind::OpencodeAgent
            | FileKind::AntigravityAgent
            | FileKind::PiAgent
    )
}

fn host_file_kind(host: &str, kind: FileKind) -> FileKind {
    match (host, kind) {
        (ANTIGRAVITY, FileKind::ClaudeSkill) => FileKind::AgentSkill,
        (PI, FileKind::AntigravityAgent) => FileKind::PiAgent,
        _ => kind,
    }
}

fn check_new_host_requirements(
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

fn reported(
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

struct FieldCheck<'a> {
    path: &'a str,
    host: Option<&'static str>,
    frontmatter: &'a Frontmatter,
    mapping: &'a Mapping,
}

impl FieldCheck<'_> {
    fn field(&self, rule: &'static Rule, key: &str, message: impl Into<String>) -> Finding {
        reported(
            rule,
            self.path,
            self.host,
            self.frontmatter.key_line(key),
            message,
        )
    }

    fn agent_name(&self, out: &mut Vec<Finding>) {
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

    fn agent_contract(&self, required: &[&str], out: &mut Vec<Finding>) {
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

    fn field_types(&self, kind: FileKind, out: &mut Vec<Finding>) {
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
}

use FieldType::{
    Boolean, Integer, Mapping as Map, OpenCodePermission, PositiveInteger, String as Text, Strings,
    Tools,
};

const CLAUDE_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("model", Text),
    ("effort", Text),
    ("permissionMode", Text),
    ("memory", Text),
    ("initialPrompt", Text),
    ("background", Boolean),
    ("omitClaudeMd", Boolean),
    ("maxTurns", Integer),
    ("autoCompactWindow", FieldType::CompactWindow),
    ("tools", Tools),
    ("disallowedTools", Tools),
    ("hooks", Map),
    ("skills", Strings),
    ("mcpServers", FieldType::StringOrObjectList),
    ("isolation", Text),
    ("experimental", Map),
];

const CLAUDE_SKILL_TYPES: &[(&str, FieldType)] = &[
    ("name", Text),
    ("description", Text),
    ("argument-hint", Text),
    ("when_to_use", Text),
    ("model", Text),
    ("effort", Text),
    ("context", Text),
    ("agent", Text),
    ("background", Boolean),
    ("disable-model-invocation", Boolean),
    ("user-invocable", Boolean),
    ("allowed-tools", Tools),
    ("disallowed-tools", Tools),
    ("hooks", Map),
    ("metadata", Map),
    ("paths", Tools),
    ("shell", Text),
    ("license", Text),
    ("compatibility", Text),
];

const CURSOR_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("name", Text),
    ("description", Text),
    ("model", Text),
    ("readonly", Boolean),
    ("is_background", Boolean),
];

const ANTIGRAVITY_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("tools", Strings),
    ("model", Text),
    ("subagent", Boolean),
    ("mainAgent", Boolean),
    ("commandExecutionPolicy", Text),
    ("mcpServers", FieldType::Objects),
    ("skills", Strings),
    ("plugins", Strings),
];

const PI_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("model", Text),
    ("tools", FieldType::PiList),
    ("extensions", FieldType::PiList),
    ("subagentOnlyExtensions", FieldType::PiList),
    ("async", FieldType::BooleanScalar),
];

const OPENCODE_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("description", Text),
    ("mode", Text),
    ("model", Text),
    ("hidden", Boolean),
    ("disable", Boolean),
    ("steps", PositiveInteger),
    ("maxSteps", Integer),
    ("tools", FieldType::LegacyToolMap),
    ("permission", OpenCodePermission),
    ("permissions", FieldType::Objects),
];

fn field_types(host: Option<&str>, kind: FileKind) -> &'static [(&'static str, FieldType)] {
    match (host, kind) {
        (Some(CLAUDE), FileKind::ClaudeSubagent) => CLAUDE_AGENT_TYPES,
        (Some(CLAUDE), FileKind::ClaudeSkill | FileKind::ClaudeCommand | FileKind::AgentSkill) => {
            CLAUDE_SKILL_TYPES
        },
        (Some(CURSOR), FileKind::CursorAgent | FileKind::ClaudeSubagent) => CURSOR_AGENT_TYPES,
        (Some(CURSOR), FileKind::CursorRule) => &[("description", Text), ("alwaysApply", Boolean)],
        (Some(OPENCODE), FileKind::OpencodeAgent) => OPENCODE_AGENT_TYPES,
        (Some(ANTIGRAVITY), FileKind::AntigravityAgent) => ANTIGRAVITY_AGENT_TYPES,
        (Some(ANTIGRAVITY), FileKind::AgentSkill) => &[("name", Text)],
        (Some(PI), FileKind::PiAgent) => PI_AGENT_TYPES,
        (Some(PI), FileKind::PiSkill | FileKind::AgentSkill) => {
            &[("name", Text), ("disable-model-invocation", Boolean)]
        },
        _ => &[],
    }
}

enum FieldType {
    String,
    Boolean,
    BooleanScalar,
    Integer,
    PositiveInteger,
    CompactWindow,
    Mapping,
    Strings,
    Objects,
    StringOrObjectList,
    Tools,
    PiList,
    LegacyToolMap,
    OpenCodePermission,
}

impl FieldType {
    fn accepts(&self, value: &Value) -> bool {
        match self {
            Self::String => value.is_string(),
            Self::Boolean => value.is_bool(),
            Self::BooleanScalar => {
                value.is_bool() || matches!(value.as_str(), Some("true" | "false"))
            },
            Self::Integer => value.is_i64() || value.is_u64(),
            Self::PositiveInteger => value.as_u64().is_some_and(|number| number > 0),
            Self::CompactWindow => value.as_u64().is_some_and(|number| number >= 100_000),
            Self::Mapping => value.is_mapping(),
            Self::Strings => value
                .as_sequence()
                .is_some_and(|items| items.iter().all(Value::is_string)),
            Self::Objects => value
                .as_sequence()
                .is_some_and(|items| items.iter().all(Value::is_mapping)),
            Self::StringOrObjectList => value.as_sequence().is_some_and(|items| {
                items
                    .iter()
                    .all(|item| item.is_string() || item.is_mapping())
            }),
            Self::Tools => value.is_string() || Self::Strings.accepts(value),
            Self::PiList => value.is_null() || Self::Tools.accepts(value),
            Self::LegacyToolMap => value.as_mapping().is_some_and(|map| {
                map.iter()
                    .all(|(key, value)| key.is_string() && value.is_bool())
            }),
            Self::OpenCodePermission => value.is_string() || value.is_mapping(),
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::String => "a string",
            Self::Boolean => "a YAML boolean",
            Self::BooleanScalar => "`true` or `false`",
            Self::Integer => "an integer",
            Self::PositiveInteger => "a positive integer",
            Self::CompactWindow => "an integer of at least 100,000",
            Self::Mapping => "a mapping",
            Self::Strings => "a list of strings",
            Self::Objects => "a list of mappings",
            Self::StringOrObjectList => "a list of strings or mappings",
            Self::Tools => "a string or a list of strings",
            Self::PiList => "a comma-separated string, an indented list, or an empty value",
            Self::LegacyToolMap => "a mapping of tool names to booleans",
            Self::OpenCodePermission => "a string or a mapping",
        }
    }
}

const BUILTINS: &[&str] = &[
    "Agent",
    "Artifact",
    "AskUserQuestion",
    "Bash",
    "CronCreate",
    "CronDelete",
    "CronList",
    "Edit",
    "EndConversation",
    "EnterPlanMode",
    "EnterWorktree",
    "ExitPlanMode",
    "ExitWorktree",
    "Glob",
    "Grep",
    "LSP",
    "ListAgents",
    "ListMcpResourcesTool",
    "ListPlugins",
    "ListSkills",
    "Monitor",
    "NotebookEdit",
    "PowerShell",
    "Read",
    "ReadMcpResourceTool",
    "REPL",
    "ScheduleWakeup",
    "SearchPlugins",
    "SearchSkills",
    "SendMessage",
    "Skill",
    "SubagentHandback",
    "Task",
    "TaskCreate",
    "TaskGet",
    "TaskList",
    "TaskOutput",
    "TaskStop",
    "TaskUpdate",
    "TodoRead",
    "TodoWrite",
    "ToolSearch",
    "WaitForMcpServers",
    "WebFetch",
    "WebSearch",
    "Workflow",
    "Write",
    "propose_skills",
];
const DISPATCH_FILTER: &[&str] = &[
    "AskUserQuestion",
    "EndConversation",
    "EnterPlanMode",
    "ScheduleWakeup",
    "WaitForMcpServers",
    "Workflow",
    "propose_skills",
];

fn tool_entries(value: &Value) -> Option<Vec<&str>> {
    if let Some(items) = value.as_sequence() {
        return items.iter().map(Value::as_str).collect();
    }
    let text = value.as_str()?;
    let mut entries = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;
    for (offset, character) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
        } else if quote.is_some() {
            if quote == Some(character) {
                quote = None;
            }
        } else if character == '(' {
            depth += 1;
        } else if character == ')' {
            depth = depth.checked_sub(1)?;
        } else if depth > 0 && matches!(character, '\'' | '"') {
            quote = Some(character);
        } else if depth == 0 && (character == ',' || character.is_whitespace()) {
            if start < offset {
                entries.push(&text[start..offset]);
            }
            start = offset + character.len_utf8();
        }
    }
    if depth != 0 || quote.is_some() || escaped {
        return None;
    }
    if start < text.len() {
        entries.push(&text[start..]);
    }
    Some(entries)
}

fn tool_base(entry: &str) -> &str {
    entry.split_once('(').map_or(entry, |(base, _)| base).trim()
}

fn is_builtin_or_mcp(tool: &str) -> bool {
    BUILTINS.contains(&tool) || is_mcp(tool)
}

fn is_mcp(tool: &str) -> bool {
    tool.strip_prefix("mcp__")
        .and_then(|name| name.split_once("__"))
        .is_some_and(|(server, operation)| !server.is_empty() && !operation.is_empty())
        && tool
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn similar_tool(candidate: &str, known: &str) -> bool {
    if candidate.eq_ignore_ascii_case(known) {
        return true;
    }
    if !candidate.is_ascii() || candidate.len().abs_diff(known.len()) > 1 {
        return false;
    }
    let prefix = candidate
        .bytes()
        .zip(known.bytes())
        .take_while(|(left, right)| left == right)
        .count();
    let candidate = &candidate.as_bytes()[prefix..];
    let known = &known.as_bytes()[prefix..];
    match (candidate, known) {
        ([_, more @ ..], original) if more == original => true,
        (original, [_, more @ ..]) if more == original => true,
        ([_, more @ ..], [_, original @ ..]) if more == original => true,
        ([first, second, more @ ..], [other_first, other_second, original @ ..]) => {
            first == other_second && second == other_first && more == original
        },
        _ => false,
    }
}

fn matches_tool(entry: &str, tool: &str, deny: bool) -> bool {
    let mut pattern = tool_base(entry);
    if pattern == tool || pattern == "*" || (tool == "Agent" && pattern == "Task") {
        return true;
    }
    if !tool.starts_with("mcp__") {
        return false;
    }
    if deny && pattern.starts_with("mcp__") && !pattern.contains('*') {
        return tool
            .strip_prefix(pattern)
            .is_some_and(|suffix| suffix.starts_with("__"));
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        pattern = prefix;
        return tool.starts_with(pattern);
    }
    false
}

fn literal_tool_list(entries: &[&str]) -> bool {
    entries.iter().all(|entry| {
        let entry = tool_base(entry);
        !entry.is_empty()
            && entry
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'*'))
            && (!entry.contains('*')
                || entry == "*"
                || entry
                    .strip_suffix('*')
                    .is_some_and(|prefix| !prefix.contains('*') && prefix.starts_with("mcp__")))
    })
}

fn broad_bash(entry: &str) -> bool {
    if matches!(entry, "Bash" | "Bash(*)") {
        return true;
    }
    let Some(command) = entry
        .strip_prefix("Bash(")
        .and_then(|value| value.strip_suffix(')'))
    else {
        return false;
    };
    let command = command.trim();
    if command == "*" {
        return true;
    }
    let (binary, args) = if let Some(binary) = command.strip_suffix(":*") {
        (binary, "*")
    } else if let Some((binary, args)) = command.split_once(char::is_whitespace) {
        (binary, args.trim())
    } else {
        return command.ends_with('*');
    };
    let binary = binary.trim_matches(['\'', '"']);
    let binary = binary.rsplit('/').next().unwrap_or(binary);
    matches!(
        binary,
        "sh" | "bash"
            | "zsh"
            | "fish"
            | "dash"
            | "ksh"
            | "python"
            | "python2"
            | "python3"
            | "ruby"
            | "perl"
            | "node"
            | "nodejs"
            | "php"
            | "pwsh"
            | "powershell"
            | "env"
            | "xargs"
    ) && args
        .split_whitespace()
        .all(|part| part == "*" || part.starts_with('-'))
        && args.ends_with('*')
}

fn settings_bash_grants(file: &CheckedFile, findings: &mut Vec<Finding>) {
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

fn broad_bash_message(entry: &str) -> String {
    format!("`{entry}` grants a broad Bash command scope")
}

fn bash_scope(finding: Finding) -> Finding {
    finding.with_help("Grant the intended command and its argument boundary. An interpreter wildcard can execute arbitrary commands.")
}

fn literal_instructions(line: &str) -> impl Iterator<Item = &str> {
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
    fn claude_tools(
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

#[derive(Clone, Copy)]
enum Container {
    Quote,
    List(usize),
}

impl Container {
    fn strip(self, line: &str) -> Option<&str> {
        match self {
            Self::Quote => quote_prefix(line),
            Self::List(_) if line.trim().is_empty() => Some(""),
            Self::List(width) => line
                .as_bytes()
                .get(..width)
                .filter(|prefix| prefix.iter().all(|byte| *byte == b' '))
                .and_then(|_| line.get(width..)),
        }
    }
}

fn leading_spaces(text: &str) -> usize {
    text.bytes().take_while(|byte| *byte == b' ').count()
}

fn quote_prefix(line: &str) -> Option<&str> {
    let indent = leading_spaces(line);
    let quote = (indent <= 3).then(|| &line[indent..])?.strip_prefix('>')?;
    Some(quote.strip_prefix([' ', '\t']).unwrap_or(quote))
}

fn list_prefix(line: &str) -> Option<(Container, &str)> {
    let indent = leading_spaces(line);
    if indent > 3 {
        return None;
    }
    let list = &line[indent..];
    let marker = if list.starts_with(['-', '+', '*']) {
        1
    } else {
        let digits = list.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&digits) || !list[digits..].starts_with(['.', ')']) {
            return None;
        }
        digits + 1
    };
    let rest = &list[marker..];
    let spaces = leading_spaces(rest);
    if spaces == 0 {
        return None;
    }
    let padding = if spaces <= 4 { spaces } else { 1 };
    Some((Container::List(indent + marker + padding), &rest[padding..]))
}

#[derive(Default)]
struct Markdown<'a> {
    prose: Vec<ProseLine<'a>>,
    snippets: Vec<Snippet>,
    unclosed: Vec<usize>,
}

struct ProseLine<'a> {
    number: usize,
    text: std::borrow::Cow<'a, str>,
}

struct Snippet {
    start: usize,
    language: String,
    source: String,
    quoted: bool,
}

struct Fence {
    marker: u8,
    width: usize,
    snippet: Snippet,
}

impl Fence {
    fn open(line: &str, number: usize, quoted: bool) -> Option<Self> {
        let (marker, width, rest) = fence_marker(line)?;
        if marker == b'`' && rest.contains('`') {
            return None;
        }
        Some(Self {
            marker,
            width,
            snippet: Snippet {
                start: number,
                language: rest
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase(),
                source: String::new(),
                quoted,
            },
        })
    }

    fn closes(&self, line: &str) -> bool {
        fence_marker(line).is_some_and(|(marker, width, rest)| {
            marker == self.marker && width >= self.width && rest.trim().is_empty()
        })
    }
}

fn fence_marker(line: &str) -> Option<(u8, usize, &str)> {
    let indent = leading_spaces(line);
    if indent > 3 {
        return None;
    }
    let line = &line[indent..];
    let marker = *line.as_bytes().first()?;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let width = line.bytes().take_while(|byte| *byte == marker).count();
    (width >= 3).then(|| (marker, width, &line[width..]))
}

impl<'a> Markdown<'a> {
    fn read(file: &'a CheckedFile) -> Self {
        let body = body(file);
        let initial_line = 1 + file.contents[..file.contents.len() - body.len()]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count();
        Self::read_body(body, initial_line)
    }

    fn read_body(body: &'a str, initial_line: usize) -> Self {
        let mut reader = MarkdownReader::default();
        for (index, line) in body.lines().enumerate() {
            reader.line(line, initial_line + index);
        }
        if let Some(open) = reader.fence {
            reader.markdown.unclosed.push(open.snippet.start);
        }
        mask_multiline_code(&mut reader.markdown.prose);
        reader.markdown
    }
}

#[derive(Default)]
struct MarkdownReader<'a> {
    markdown: Markdown<'a>,
    containers: Vec<Container>,
    fence: Option<Fence>,
    in_comment: bool,
    example_section: Option<usize>,
}

impl<'a> MarkdownReader<'a> {
    fn line(&mut self, line: &'a str, number: usize) {
        let mut rest = line;
        let mut matched = 0;
        for container in &self.containers {
            let Some(inner) = container.strip(rest) else {
                break;
            };
            rest = inner;
            matched += 1;
        }
        if self.fenced_line(rest, matched) {
            return;
        }
        self.containers.truncate(matched);
        while let Some((container, inner)) = quote_prefix(rest)
            .map(|inner| (Container::Quote, inner))
            .or_else(|| list_prefix(rest))
        {
            self.containers.push(container);
            rest = inner;
        }
        let quoted = self
            .containers
            .iter()
            .any(|container| matches!(container, Container::Quote));
        if !self.in_comment {
            self.fence = Fence::open(rest, number, quoted);
            if self.fence.is_some() {
                return;
            }
        }
        if leading_spaces(rest) > 3 || rest.starts_with('\t') {
            return;
        }
        let text = strip_comments(rest, &mut self.in_comment);
        if !quoted && self.is_prose(&text) {
            self.markdown.prose.push(ProseLine { number, text });
        }
    }

    fn fenced_line(&mut self, line: &str, matched: usize) -> bool {
        let Some(mut open) = self.fence.take() else {
            return false;
        };
        if matched < self.containers.len() {
            self.markdown.unclosed.push(open.snippet.start);
            return false;
        }
        if open.closes(line) {
            self.markdown.snippets.push(open.snippet);
        } else {
            open.snippet.source.push_str(line);
            open.snippet.source.push('\n');
            self.fence = Some(open);
        }
        true
    }

    fn is_prose(&mut self, text: &str) -> bool {
        if let Some((level, heading)) = markdown_heading(text) {
            if matches!(
                heading.to_ascii_lowercase().as_str(),
                "example" | "examples" | "usage examples"
            ) {
                self.example_section = Some(level);
                return false;
            }
            if self.example_section.is_some_and(|section| level <= section) {
                self.example_section = None;
            }
        }
        self.example_section.is_none()
    }
}

fn strip_comments<'a>(mut text: &'a str, in_comment: &mut bool) -> std::borrow::Cow<'a, str> {
    if !*in_comment && !text.contains("<!--") {
        return text.into();
    }
    let mut prose = String::new();
    loop {
        if *in_comment {
            let Some((_, next)) = text.split_once("-->") else {
                break;
            };
            text = next;
            *in_comment = false;
        }
        let spans = code_spans(text);
        let Some((start, _)) = text.match_indices("<!--").find(|(index, _)| {
            !spans
                .iter()
                .any(|(start, end, _)| (*start..*end).contains(index))
        }) else {
            prose.push_str(text);
            break;
        };
        let (before, after) = text.split_at(start);
        prose.push_str(before);
        let after = &after[4..];
        *in_comment = true;
        text = after;
    }
    prose.into()
}

fn markdown_heading(line: &str) -> Option<(usize, &str)> {
    let line = line.trim();
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let text = line[level..].strip_prefix(char::is_whitespace)?;
    Some((level, text.trim_end_matches('#').trim()))
}

fn code_spans(line: &str) -> Vec<(usize, usize, &str)> {
    let mut spans = Vec::new();
    let mut offset = 0;
    while let Some(ticks) = line[offset..].find('`') {
        let start = offset + ticks;
        let length = line[start..]
            .bytes()
            .take_while(|byte| *byte == b'`')
            .count();
        offset = start + length;
        if line[..start].ends_with('\\') {
            continue;
        }
        let mut search = offset;
        while let Some(next) = line[search..].find('`') {
            let end = search + next;
            let closing = line[end..].bytes().take_while(|byte| *byte == b'`').count();
            search = end + closing;
            if closing == length {
                spans.push((start, search, line[offset..end].trim()));
                offset = search;
                break;
            }
        }
    }
    spans
}

fn mask_multiline_code(lines: &mut [ProseLine<'_>]) {
    let mut start = 0;
    while start < lines.len() {
        if lines[start].text.trim().is_empty() || markdown_heading(&lines[start].text).is_some() {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < lines.len()
            && lines[end].number == lines[end - 1].number + 1
            && !lines[end].text.trim().is_empty()
            && markdown_heading(&lines[end].text).is_none()
        {
            end += 1;
        }
        if end - start > 1
            && lines[start..end]
                .iter()
                .filter(|line| line.text.contains('`'))
                .count()
                >= 2
        {
            mask_paragraph_spans(&mut lines[start..end]);
        }
        start = end;
    }
}

fn mask_paragraph_spans(lines: &mut [ProseLine<'_>]) {
    let paragraph = lines
        .iter()
        .map(|line| line.text.as_ref())
        .collect::<Vec<_>>()
        .join("\n");
    let mut spans = code_spans(&paragraph)
        .into_iter()
        .filter(|(start, end, _)| paragraph[*start..*end].contains('\n'))
        .peekable();
    let mut offset = 0;
    for line in lines {
        let mut cursor = 0;
        let mut remaining = String::new();
        let limit = offset + line.text.len();
        while let Some((start, end, _)) =
            spans.peek().copied().filter(|(start, _, _)| *start < limit)
        {
            let lower = start.saturating_sub(offset);
            let upper = end.min(limit) - offset;
            remaining.push_str(&line.text[cursor..lower]);
            remaining.push(' ');
            cursor = upper;
            if end > limit {
                break;
            }
            spans.next();
        }
        if cursor != 0 {
            remaining.push_str(&line.text[cursor..]);
            line.text = remaining.into();
        }
        offset = limit + 1;
    }
}

fn inline_text(line: &str, include_code: bool) -> String {
    let mut text = String::new();
    let mut cursor = 0;
    for (start, end, code) in code_spans(line) {
        text.push_str(&line[cursor..start]);
        if include_code {
            text.push_str(code);
        } else {
            text.push(' ');
        }
        cursor = end;
    }
    text.push_str(&line[cursor..]);
    strip_quoted_text(&text)
}

fn strip_quoted_text(text: &str) -> String {
    let mut result = String::new();
    let mut offset = 0;
    for range in quote_spans(text) {
        result.push_str(&text[offset..range.start]);
        result.push(' ');
        offset = range.end;
    }
    result.push_str(&text[offset..]);
    result
}

fn quote_spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut offset = 0;
    while let Some((start, mark)) = text[offset..]
        .char_indices()
        .find(|(_, mark)| matches!(mark, '"' | '\'' | '“' | '‘'))
    {
        let start = offset + start;
        let content = start + mark.len_utf8();
        offset = content;
        if text[..start].ends_with('\\')
            || (mark == '\'' && text[..start].ends_with(char::is_alphanumeric))
        {
            continue;
        }
        let close = match mark {
            '“' => '”',
            '‘' => '’',
            other => other,
        };
        if let Some(end) = text[content..].find(close) {
            offset = content + end + close.len_utf8();
            ranges.push(start..offset);
        }
    }
    ranges
}

const ROOT_MARKERS: &[(&str, ReferenceRoot)] = &[
    ("${CLAUDE_SKILL_DIR}/", ReferenceRoot::Skill),
    ("<SKILL_DIR>/", ReferenceRoot::Skill),
    ("${CLAUDE_PLUGIN_ROOT}/", ReferenceRoot::Plugin),
    ("<PLUGIN_ROOT>/", ReferenceRoot::Plugin),
    ("${CLAUDE_PROJECT_DIR}/", ReferenceRoot::Project),
    ("<PROJECT_ROOT>/", ReferenceRoot::Project),
];

#[derive(Clone, Copy)]
enum ReferenceRoot {
    Skill,
    Plugin,
    Project,
}

struct PathCheck<'a> {
    ctx: &'a Context,
    path: &'a str,
    skill: bool,
}

impl PathCheck<'_> {
    fn check(&self, host: Option<&'static str>, prose: &[ProseLine<'_>], out: &mut Vec<Finding>) {
        let mut seen = BTreeSet::new();
        let plugin = host.and_then(|host| self.ctx.discovery.plugin_root(host, self.path));
        let directory = parent_path(self.path);
        let reference_labels = markdown_reference_labels(prose);
        for line in prose {
            let definition = link_definition(&line.text)
                .filter(|(label, _)| reference_labels.contains(label))
                .map(|(_, path)| path)
                .filter(|path| !has_elision(path));
            for target in prose_paths(&line.text).into_iter().chain(definition) {
                if !seen.insert(target) {
                    continue;
                }
                let (base, bound, relative) =
                    match ROOT_MARKERS.iter().find_map(|(prefix, root)| {
                        target.strip_prefix(prefix).map(|path| (*root, path))
                    }) {
                        Some((ReferenceRoot::Skill, path)) if self.skill => {
                            (directory, directory, path)
                        },
                        Some((ReferenceRoot::Plugin, path)) if plugin.is_some() => {
                            let root = plugin.unwrap_or_default();
                            (root, root, path)
                        },
                        Some((ReferenceRoot::Project, path))
                            if plugin.is_none() && self.ctx.virtual_assets.is_none() =>
                        {
                            ("", "", path)
                        },
                        Some(_) => continue,
                        None => (directory, plugin.unwrap_or_default(), target),
                    };
                let Some(relative) = concrete_path(relative) else {
                    continue;
                };
                let evidence = self.resolve_asset(base, bound, &relative);
                let (message, missing_reference) = match evidence {
                    AssetStatus::Missing(path) => (
                        format!("Local artifact reference `{target}` does not exist"),
                        Some(path),
                    ),
                    AssetStatus::Escapes => (
                        format!("Local artifact reference `{target}` escapes its known root"),
                        None,
                    ),
                    AssetStatus::Present | AssetStatus::Unknown => continue,
                };
                let mut finding = reported(&WLX006, self.path, host, Some(line.number), message);
                finding.missing_reference = missing_reference;
                out.push(finding);
            }
        }
    }

    fn resolve_asset(&self, base: &str, bound: &str, relative: &str) -> AssetStatus {
        let joined = if base.is_empty() {
            relative.to_owned()
        } else {
            format!("{base}/{relative}")
        };
        let Some(path) = crate::discovery::normalize_from("", &joined) else {
            return AssetStatus::Escapes;
        };
        if !within(&path, bound) {
            return AssetStatus::Escapes;
        }
        if self
            .ctx
            .config
            .exclude
            .iter()
            .any(|excluded| crate::config::path_prefix_matches(&path, excluded))
        {
            return AssetStatus::Unknown;
        }
        if self.ctx.virtual_assets.is_some() {
            return if self
                .ctx
                .virtual_paths
                .iter()
                .any(|entry| within(entry, &path))
            {
                AssetStatus::Present
            } else {
                AssetStatus::Missing(path)
            };
        }
        let Ok(root) = self.ctx.root.canonicalize() else {
            return AssetStatus::Unknown;
        };
        let mut current = root.clone();
        for part in path.split('/').filter(|part| !part.is_empty()) {
            current.push(part);
            current = match current.canonicalize() {
                Ok(resolved) if resolved.starts_with(&root) => resolved,
                Ok(_) => return AssetStatus::Escapes,
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return AssetStatus::Missing(path);
                },
                Err(_) => return AssetStatus::Unknown,
            };
        }
        AssetStatus::Present
    }
}

enum AssetStatus {
    Missing(String),
    Escapes,
    Present,
    Unknown,
}

fn parent_path(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

fn within(path: &str, root: &str) -> bool {
    root.is_empty()
        || path == root
        || path
            .strip_prefix(root)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn path_without_suffix(path: &str) -> &str {
    path.split_once(['#', '?']).map_or(path, |(path, _)| path)
}

fn has_elision(path: &str) -> bool {
    path.contains("...")
        && path_without_suffix(path)
            .split('/')
            .any(|segment| segment == "...")
}

fn concrete_path(path: &str) -> Option<String> {
    let path = path_without_suffix(path);
    if path.is_empty()
        || path.starts_with(['/', '~', '#'])
        || path.contains([':', '<', '>', '{', '}', '*', '$', '\\', '&'])
    {
        return None;
    }
    let mut decoded = Vec::with_capacity(path.len());
    let mut remaining = path.as_bytes();
    while let [first, rest @ ..] = remaining {
        if *first == b'%' {
            let [high, low, tail @ ..] = rest else {
                return None;
            };
            let high = char::from(*high).to_digit(16)?;
            let low = char::from(*low).to_digit(16)?;
            decoded.push(u8::try_from(high * 16 + low).ok()?);
            remaining = tail;
        } else {
            decoded.push(*first);
            remaining = rest;
        }
    }
    let path = String::from_utf8(decoded).ok()?;
    (!path.starts_with('/') && !path.contains(['\\', ':', '\0'])).then_some(path)
}

const BARE_PATH_PUNCTUATION: [char; 7] = ['`', '\'', '"', '*', ',', '.', ';'];

fn starts_with_root_marker(path: &str) -> bool {
    ROOT_MARKERS
        .iter()
        .any(|(prefix, _)| path.starts_with(prefix))
}

/// Strips sentence punctuation, keeping a closing bracket only when the path opened it.
fn trim_path_end(mut path: &str) -> &str {
    loop {
        let trimmed = path.trim_end_matches(BARE_PATH_PUNCTUATION);
        let closes = |open: char, close: char| {
            trimmed.matches(close).count() > trimmed.matches(open).count()
        };
        let next = match trimmed.chars().next_back() {
            Some(')') if closes('(', ')') => &trimmed[..trimmed.len() - 1],
            Some(']') if closes('[', ']') => &trimmed[..trimmed.len() - 1],
            Some('!' | '?' | ':') => &trimmed[..trimmed.len() - 1],
            _ => trimmed,
        };
        if next.len() == path.len() {
            return path;
        }
        path = next;
    }
}

fn bare_rooted_path(part: &str) -> Option<&str> {
    let part = part.trim_start_matches(BARE_PATH_PUNCTUATION);
    let path = trim_path_end(part);
    let suffix = &part[path.len()..];
    // A terminal elision would otherwise look like a concrete parent path.
    let terminal_elision = path.ends_with('/')
        && suffix.starts_with("...")
        && !suffix.starts_with("....")
        && path_without_suffix(path) == path;
    (starts_with_root_marker(path) && !terminal_elision && !has_elision(path)).then_some(path)
}

fn code_elision_at(code: &str, candidate: &str) -> bool {
    let source = code.as_bytes().as_ptr_range();
    if !source.contains(&candidate.as_ptr()) {
        return false;
    }
    let offset = candidate.as_ptr().addr() - source.start.addr();
    // An elision in another whitespace-delimited argument cannot suppress this candidate.
    let path = code[offset..].split_whitespace().next().unwrap_or_default();
    has_elision(path)
}

fn quoted_rooted_paths(code: &str) -> impl Iterator<Item = (&str, &str)> {
    let separates_words =
        |ch: char| ch.is_whitespace() || matches!(ch, ';' | '|' | '&' | '(' | ')');
    quote_spans(code).into_iter().filter_map(move |range| {
        // Adjacent text may extend a quoted fragment into a larger path.
        if !code[..range.start]
            .chars()
            .next_back()
            .is_none_or(separates_words)
            || !code[range.end..].chars().next().is_none_or(separates_words)
        {
            return None;
        }
        let quoted = &code[range];
        let mut chars = quoted.chars();
        chars.next();
        chars.next_back();
        let path = chars.as_str();
        let relative = ROOT_MARKERS
            .iter()
            .find_map(|(prefix, _)| path.strip_prefix(prefix))?;
        let trailing_backslashes = path.len() - path.trim_end_matches('\\').len();
        if trailing_backslashes % 2 != 0 {
            return None;
        }
        // Only the portion used to check the file can claim its bare references.
        concrete_path(relative).map(|_| (path_without_suffix(quoted), path))
    })
}

fn in_quoted_path(quotes: &[&str], path: &str) -> bool {
    let address = path.as_ptr().addr();
    let index = quotes.partition_point(|quote| quote.as_ptr().addr() + quote.len() <= address);
    quotes
        .get(index)
        .is_some_and(|quote| quote.as_ptr().addr() <= address)
}

fn prose_paths(line: &str) -> Vec<&str> {
    let spans = code_spans(line);
    let may_have_elisions = line.contains("...");
    let mut found = Vec::new();
    let mut quoted_paths = Vec::new();
    for &(_, _, code) in &spans {
        let path = code.strip_prefix("./").unwrap_or(code);
        let elided = may_have_elisions && has_elision(path);
        // A span with spaces may be one path or several arguments. Keep the whole candidate.
        if (path.starts_with("references/") || starts_with_root_marker(path))
            && (!elided || path.contains(char::is_whitespace))
        {
            found.push(code);
        }
        let first_quote = quoted_paths.len();
        let mut quoted_elision = false;
        if may_have_elisions && code.contains("...") {
            for (quoted, path) in quoted_rooted_paths(code) {
                quoted_paths.push(quoted);
                if has_elision(path) {
                    quoted_elision = true;
                } else {
                    found.push(path);
                }
            }
        }
        let quotes = &quoted_paths[first_quote..];
        if elided || quoted_elision {
            found.extend(
                code.split_whitespace()
                    .filter_map(bare_rooted_path)
                    .filter(|path| !in_quoted_path(quotes, path)),
            );
        }
    }
    let elided_link_starts = collect_link_paths(line, &spans, &mut found);
    if !may_have_elisions {
        found.extend(line.split_whitespace().filter_map(bare_rooted_path));
        return found;
    }
    for path in line.split_whitespace().filter_map(bare_rooted_path) {
        let address = path.as_ptr().addr();
        let offset = address - line.as_ptr().addr();
        let span = spans.partition_point(|&(_, end, _)| end <= offset);
        if spans
            .get(span)
            .is_some_and(|&(_, _, code)| code_elision_at(code, path))
            || in_quoted_path(&quoted_paths, path)
            || elided_link_starts.binary_search(&address).is_ok()
        {
            continue;
        }
        found.push(path);
    }
    found
}

fn collect_link_paths<'a>(
    line: &'a str,
    spans: &[(usize, usize, &str)],
    found: &mut Vec<&'a str>,
) -> Vec<usize> {
    let mut elided_starts = Vec::new();
    let quotations = quote_spans(line);
    for (index, _) in line.match_indices("](") {
        if quotations.iter().any(|quote| quote.contains(&index))
            || spans
                .iter()
                .any(|(start, end, _)| (*start..*end).contains(&index))
            || !line[..index].contains('[')
        {
            continue;
        }
        let tail = line[index + 2..].trim_start();
        if let Some(target) = link_destination(tail) {
            if has_elision(target) {
                elided_starts.push(target.as_ptr().addr());
            } else {
                found.push(target);
            }
        }
    }
    elided_starts
}

fn link_definition(line: &str) -> Option<(String, &str)> {
    let (label, destination) = line.trim_start().strip_prefix('[')?.split_once("]:")?;
    let destination = destination.trim_start();
    if label.is_empty() || label.contains(['[', ']']) || destination.is_empty() {
        return None;
    }
    let path = if let Some(angle) = destination.strip_prefix('<') {
        angle.split_once('>')?.0
    } else {
        destination.split_whitespace().next()?
    };
    Some((reference_label(label), path))
}

fn reference_label(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn markdown_reference_labels(lines: &[ProseLine<'_>]) -> BTreeSet<String> {
    let mut labels = BTreeSet::new();
    for line in lines {
        let text = inline_text(&line.text, false);
        if link_definition(&text).is_some() {
            continue;
        }
        let mut tail = text.as_str();
        while let Some((before, part)) = tail.split_once('[') {
            let Some((label, after)) = part.split_once(']') else {
                break;
            };
            tail = after;
            if before.ends_with('\\')
                || label.is_empty()
                || label.contains('[')
                || after.starts_with('(')
            {
                continue;
            }
            if let Some((target, remaining)) = after
                .strip_prefix('[')
                .and_then(|next| next.split_once(']'))
            {
                labels.insert(reference_label(if target.is_empty() {
                    label
                } else {
                    target
                }));
                tail = remaining;
            } else {
                labels.insert(reference_label(label));
            }
        }
    }
    labels
}

fn link_destination(text: &str) -> Option<&str> {
    if let Some(angle) = text.strip_prefix('<') {
        if !ROOT_MARKERS
            .iter()
            .any(|(prefix, _)| text.starts_with(prefix))
        {
            let (target, tail) = angle.split_once('>')?;
            return (tail.contains(')') && !target.contains('<')).then_some(target);
        }
    }
    let mut depth = 0;
    for (index, character) in text.char_indices() {
        match character {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(&text[..index]),
            ')' => depth -= 1,
            c if c.is_whitespace() && depth == 0 => {
                let tail = text[index..].trim_start();
                return (tail.starts_with(['"', '\'']) && tail.contains(')'))
                    .then_some(&text[..index]);
            },
            _ => {},
        }
    }
    None
}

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
const SKILL_LINE_LIMIT: usize = 500;
const SKILL_CHARACTER_LIMIT: usize = 20_000;
const PHASE_LINE_LIMIT: usize = 400;
const REFERENCE_LINE_LIMIT: usize = 100;
const HEADER_CHARACTER_LIMIT: usize = 12;
const LISTING_CHARACTER_LIMIT: usize = 250;

impl FieldCheck<'_> {
    fn description_guidelines(&self, skill: bool, out: &mut Vec<Finding>) {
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

    fn block_description(&self) -> bool {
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

    fn description_xml(&self, out: &mut Vec<Finding>) {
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

impl Content<'_> {
    fn check_prose_guidelines(&self, host: Option<&'static str>, out: &mut Vec<Finding>) {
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

    fn skill_structure(&self, host: Option<&'static str>, out: &mut Vec<Finding>) {
        let path = &self.file.rel;
        let contents = &self.file.contents;
        if contents.lines().count() > SKILL_LINE_LIMIT
            || contents.chars().count() > SKILL_CHARACTER_LIMIT
        {
            out.push(reported(&WLG005, path, host, None,
                format!("Keep the skill at or below {SKILL_LINE_LIMIT} lines and {SKILL_CHARACTER_LIMIT} characters")));
        }
        if let Some((line, heading)) = placeholder_heading(&self.markdown, contents.lines().count())
        {
            out.push(reported(
                &WLG005,
                path,
                host,
                Some(line),
                format!("Skill section `{heading}` has only placeholder content"),
            ));
        }

        let assets = self.companion_markdown();
        companion_findings(path, contents, host, &assets, out);
    }

    fn companion_markdown(&self) -> Vec<Companion> {
        let directory = parent_path(&self.file.rel);
        let prefix = if directory.is_empty() {
            String::new()
        } else {
            format!("{directory}/")
        };
        if let Some(assets) = &self.ctx.virtual_assets {
            return assets
                .iter()
                .filter_map(|(path, evidence)| {
                    let relative = path.strip_prefix(&prefix)?;
                    is_companion(relative).then(|| Companion {
                        relative: relative.to_owned(),
                        contents: evidence.contents.clone(),
                    })
                })
                .collect();
        }
        disk_companions(&self.ctx.root, &self.ctx.root.join(directory))
    }
}

fn disk_companions(scan_root: &Path, directory: &Path) -> Vec<Companion> {
    let scan_root = if scan_root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        scan_root
    };
    let mut files = Vec::new();
    let Ok(scan_root) = scan_root.canonicalize() else {
        return files;
    };
    let Ok(root) = directory.canonicalize() else {
        return files;
    };
    if !root.starts_with(scan_root) {
        return files;
    }
    for name in ["phases", "references"] {
        read_companions(&root, &root.join(name), &mut files);
    }
    files.sort_by(|left, right| left.relative.cmp(&right.relative));
    files
}

fn companion_findings(
    path: &str,
    skill: &str,
    host: Option<&'static str>,
    assets: &[Companion],
    out: &mut Vec<Finding>,
) {
    let directory = parent_path(path);
    for item in assets {
        let Some(contents) = &item.contents else {
            continue;
        };
        let member = if directory.is_empty() {
            item.relative.clone()
        } else {
            format!("{directory}/{}", item.relative)
        };
        if item.relative.starts_with("phases/") && contents.lines().count() > PHASE_LINE_LIMIT {
            out.push(reported(
                &WLG005,
                &member,
                host,
                None,
                format!("Phase `{}` exceeds {PHASE_LINE_LIMIT} lines", item.relative),
            ));
        }
        if !item.relative.starts_with("references/") {
            continue;
        }
        if contents.lines().count() > REFERENCE_LINE_LIMIT && !opens_with_contents(contents) {
            out.push(reported(&WLG005, &member, host, None, format!("Reference `{}` exceeds {REFERENCE_LINE_LIMIT} lines and needs a contents list near the top", item.relative)));
        }
        if !reference_is_used(skill, &item.relative, assets) {
            out.push(reported(
                &WLG005,
                &member,
                host,
                None,
                format!(
                    "Reference `{}` is unreferenced by the skill and its companion files",
                    item.relative
                ),
            ));
        }
    }
}

fn reference_is_used(skill: &str, relative: &str, assets: &[Companion]) -> bool {
    let logical = crate::hosts::variant_path(Path::new(relative))
        .ok()
        .flatten()
        .map(|(path, _)| {
            path.to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/")
        });
    let reference = logical.as_deref().unwrap_or(relative);
    references_companion(skill, reference)
        || assets
            .iter()
            .filter(|other| other.relative != relative)
            .any(|other| {
                other
                    .contents
                    .as_ref()
                    .is_none_or(|contents| references_companion(contents, reference))
            })
}

pub(crate) fn authored_companions(root: &Path, path: &Path, body: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    if path.file_name().is_some_and(|name| name == "SKILL.md") {
        let companions = disk_companions(root, path.parent().unwrap_or(root));
        companion_findings(
            &path
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/"),
            body,
            None,
            &companions,
            &mut out,
        );
    }
    out
}

fn emphasis(prose: &str) -> Option<&str> {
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

fn placeholder_heading<'a>(
    markdown: &'a Markdown<'_>,
    file_lines: usize,
) -> Option<(usize, &'a str)> {
    let mut headings = markdown
        .prose
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            markdown_heading(&line.text).map(|(_, heading)| (index, heading))
        })
        .peekable();
    while let Some((index, heading)) = headings.next() {
        let (end, end_line) = headings
            .peek()
            .map_or((markdown.prose.len(), file_lines + 1), |(next, _)| {
                (*next, markdown.prose[*next].number)
            });
        let start_line = markdown.prose[index].number;
        let visible = &markdown.prose[index + 1..end];
        if visible.len() < end_line.saturating_sub(start_line + 1) {
            continue;
        }
        let mut content = visible
            .iter()
            .map(|line| line.text.trim())
            .filter(|text| !text.is_empty());
        let placeholder = match content.next() {
            Some(line) => matches!(
                line.trim_matches(['*', '_', '.', '(', ')'])
                    .to_ascii_lowercase()
                    .as_str(),
                "n/a" | "not applicable" | "todo" | "tbd"
            ),
            None => matches!(
                heading,
                "Overview"
                    | "When to Use"
                    | "When NOT to Use"
                    | "Arguments"
                    | "Constants"
                    | "Core Process"
                    | "Techniques"
                    | "Common Rationalizations"
                    | "Red Flags"
                    | "Verification"
                    | "References"
                    | "Error Handling"
                    | "State Management"
            ),
        };
        if placeholder && content.next().is_none() {
            return Some((start_line, heading));
        }
    }
    None
}

struct Companion {
    relative: String,
    contents: Option<String>,
}

fn is_companion(path: &str) -> bool {
    (path.starts_with("phases/") || path.starts_with("references/"))
        && Path::new(path)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

fn read_companions(root: &Path, directory: &Path, files: &mut Vec<Companion>) {
    if !directory
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir())
    {
        return;
    }
    let Ok(entries) = directory.read_dir() else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            read_companions(root, &path, files);
        } else if let Some(relative) = path.strip_prefix(root).ok().and_then(Path::to_str) {
            let relative = relative.replace(std::path::MAIN_SEPARATOR, "/");
            if is_companion(&relative) {
                let contents = entry
                    .file_type()
                    .ok()
                    .filter(std::fs::FileType::is_file)
                    .and_then(|_| std::fs::read_to_string(&path).ok());
                files.push(Companion { relative, contents });
            }
        }
    }
}

fn references_companion(contents: &str, relative: &str) -> bool {
    let basename = relative.rsplit('/').next().unwrap_or(relative);
    contents.contains(relative)
        || contents.contains(&format!("]({basename})"))
        || contents.contains(&format!("]({basename}#"))
        || contents.contains("references/$")
        || contents.contains("references/{")
        || contents.contains("references/<")
}

fn opens_with_contents(contents: &str) -> bool {
    contents.lines().take(20).any(|line| {
        markdown_heading(line).is_some_and(|(_, heading)| {
            matches!(
                heading.to_ascii_lowercase().as_str(),
                "contents" | "table of contents" | "on this page"
            )
        }) || (line.trim_start().starts_with("- [") && line.contains("](#"))
    })
}
