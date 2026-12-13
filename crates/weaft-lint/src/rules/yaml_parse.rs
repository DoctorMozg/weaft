//! Detect malformed YAML in discovered host files.

use crate::context::Context;
use crate::discovery::FileKind;
use crate::finding::{Finding, Severity};
use crate::hosts::rules::WLS004;
use crate::spec::{Basis, Example, RuleSpec};

const SPEC: RuleSpec = RuleSpec {
    rule: &WLS004,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "A leading YAML frontmatter block in a discovered host file fails to parse. \
              Hard/error for installed Claude Code subagents, which Claude Code skips. \
              Recommendation/warning for Claude Code skills, commands and rules, which load \
              degraded, and for Cursor, OpenCode and other discovered host files. \
              Explicit prompt files are outside this rule's scope.",
    hosts: &[
        "agents-md",
        "antigravity",
        "claude-code",
        "codex",
        "cursor",
        "opencode",
        "pi",
    ],
    source: "https://code.claude.com/docs/en/sub-agents#subagent-files-claude-code-skips",
    checked_on: "2026-12-12",
    counterparts: &[],
    pass: Example {
        files: &[(
            ".claude/agents/reviewer.md",
            "---\nname: reviewer\ndescription: Reviews code\n---\nReview the change.\n",
        )],
        config: "",
    },
    fail: Example {
        files: &[(
            ".claude/agents/reviewer.md",
            "---\nname: reviewer\ndescription: @review\n---\nReview the change.\n",
        )],
        config: "",
    },
};

pub const SPECS: &[RuleSpec] = &[SPEC];

/// Emit one finding per malformed block, using the documented host behavior.
pub fn check(ctx: &Context, out: &mut Vec<Finding>) {
    for file in ctx
        .files
        .iter()
        .filter(|file| file.reported_kind != FileKind::Prompt)
    {
        let Some(error) = file
            .frontmatter
            .as_ref()
            .and_then(|frontmatter| frontmatter.error.as_ref())
        else {
            continue;
        };

        if ctx.config.hosts.is_some() && !ctx.hosts.iter().any(|host| ctx.host_reads(host, file)) {
            continue;
        }

        let claude_reads = ctx.host_reads("claude-code", file);
        let (severity, help) = match file.kind {
            FileKind::ClaudeSubagent if claude_reads => (
                SPEC.default,
                "Hard requirement. Fix the YAML frontmatter. Claude Code skips this subagent.",
            ),
            FileKind::ClaudeSkill | FileKind::ClaudeCommand | FileKind::ClaudeRule
                if claude_reads =>
            {
                (
                    Severity::Warning,
                    "Recommendation. Fix the YAML frontmatter. Claude Code loads this file in a degraded state.",
                )
            },
            _ => (
                Severity::Warning,
                "Recommendation. Fix the YAML frontmatter so its fields can be read.",
            ),
        };
        let mut finding = Finding::new(
            SPEC.rule,
            severity,
            &file.rel,
            format!("Invalid YAML frontmatter: {}", error.message),
        )
        .at(error.line, error.column)
        .with_help(help);
        if let Some(host) = file
            .entry
            .and_then(|entry| entry.primary)
            .filter(|host| ctx.host_reads(host, file))
        {
            finding = finding.for_host(host);
        }
        out.push(finding);
    }
}
