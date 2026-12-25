//! Tool grants and the instructions that call them.

pub(crate) mod grammar;
pub(crate) mod instructions;

use crate::hosts::rules::{WLC012, WLC013, WLC014};
use crate::rules::content::CLAUDE;
use crate::rules::content::examples::{
    AGENT, CLAUDE_AGENTS, SKILL, VALID_AGENT, example, prompt, spec,
};
use crate::spec::RuleSpec;

pub(crate) const SPECS: &[RuleSpec] = &[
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
];
