//! Schema checks for native Claude Code frontmatter.

use yaml_serde::Mapping;

use crate::context::{CheckedFile, Context};
use crate::file_kind::FileKind;
use crate::finding::{Finding, Severity};
use crate::frontmatter::Frontmatter;
use crate::hosts::CLAUDE;
use crate::hosts::rules::{WLS006, WLS007, WLS008, WLS009};
use crate::spec::{Basis, Example, RuleSpec};

use super::tables::keys::{
    CHECKED_ON, CLAUDE_SKILLS, CLAUDE_SKIPS, MODEL_CHECKED_ON, VALUES, ValueRow,
};

const NAME_CAP: usize = 256;
const LISTING_CAP: usize = 1_536;
const AGENT_PATH: &str = ".claude/agents/reviewer.md";
const SKILL_PATH: &str = ".claude/skills/review/SKILL.md";
const AGENT_PASS: Example = Example {
    files: &[(
        AGENT_PATH,
        "---\nname: reviewer\ndescription: Reviews code\n---\nReview the change.\n",
    )],
    config: "",
};
const SKILL_PASS: Example = Example {
    files: &[(
        SKILL_PATH,
        "---\ndescription: Reviews code\neffort: high\nmodel: opusplan[1m]\n---\nReview the change.\n",
    )],
    config: "",
};
const LONG_LISTING: &str = concat!(
    "---\ndescription: |\n",
    "  Review Rust changes and check that existing callers still work when inputs are empty or missing.\n",
    "  Look for initialization failures and describe how a caller can recover from a partial operation.\n",
    "  Identify where cancellation is handled and whether the result remains visible to other callers.\n",
    "  Check that files are read from the intended paths and that error messages identify their inputs.\n",
    "  Review renamed configuration fields for callers who populate them through a template or script.\n",
    "  Consider whether repeated runs have the same output and whether simultaneous runs are supported.\n",
    "  Check whether spaces, quotes, and non-ASCII characters in file names change the command behavior.\n",
    "  Identify any generated files whose contents depend on the traversal order of a directory listing.\n",
    "  Look for tests that exercise the public entry point as well as tests for the underlying function.\n",
    "when_to_use: |\n",
    "  Use when reviewing a pull request that changes how the command line handles local configuration.\n",
    "  Use when comparing old and new results after moving code between the runner and its dependencies.\n",
    "  Use when a test fails only on one platform and the difference seems related to paths or timing.\n",
    "  Use when evaluating whether an error message gives enough information to reproduce the problem.\n",
    "  Use when inspecting changes to a generated reference page as part of a larger feature revision.\n",
    "  Use when a dependency changes the data shape exposed to other modules during normal operations.\n",
    "  Use when making sure a fix for a configuration problem works from a nested checkout directory.\n",
    "  Use when verifying CLI defaults against a real project that contains multiple selected hosts.\n",
    "---\nReview the change.\n",
);

const REQUIRED: RuleSpec = RuleSpec {
    rule: &WLS006,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "A native Claude Code subagent is missing name or description. Claude Code skips the file. Present but blank, null, or other non-string values warn because their loading behavior is unverified.",
    hosts: &[CLAUDE],
    source: CLAUDE_SKIPS,
    checked_on: CHECKED_ON,
    counterparts: &[],
    pass: AGENT_PASS,
    fail: Example {
        files: &[(AGENT_PATH, "---\nname: reviewer\n---\nReview the change.\n")],
        config: "",
    },
};

const AGENT_NAME: RuleSpec = RuleSpec {
    rule: &WLS007,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "A Claude Code subagent name exceeds 256 characters, contains a colon, or starts with a hyphen. Claude Code skips the file.",
    hosts: &[CLAUDE],
    source: CLAUDE_SKIPS,
    checked_on: CHECKED_ON,
    counterparts: &[],
    pass: AGENT_PASS,
    fail: Example {
        files: &[(
            AGENT_PATH,
            "---\nname: '-reviewer'\ndescription: Reviews code\n---\nReview the change.\n",
        )],
        config: "",
    },
};

const ENUM_VALUE: RuleSpec = RuleSpec {
    rule: &WLS008,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "A Claude Code skill, command, or subagent field has a value outside its documented set. Model checks are advisory because provider IDs and deployment names can also be valid. [Claude Code agent fields](https://code.claude.com/docs/en/sub-agents#frontmatter-reference), [Claude Code model configuration](https://code.claude.com/docs/en/model-config), [opusplan model setting](https://code.claude.com/docs/en/model-config#opusplan-model-setting).",
    hosts: &[CLAUDE],
    source: CLAUDE_SKILLS,
    checked_on: MODEL_CHECKED_ON,
    counterparts: &[],
    pass: SKILL_PASS,
    fail: Example {
        files: &[(
            SKILL_PATH,
            "---\ndescription: Reviews code\neffort: maximal\n---\nReview the change.\n",
        )],
        config: "",
    },
};

const LISTING: RuleSpec = RuleSpec {
    rule: &WLS009,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "A Claude Code skill's combined description and when_to_use exceed the default 1,536-character skill listing limit. Claude Code truncates the listing text.",
    hosts: &[CLAUDE],
    source: CLAUDE_SKILLS,
    checked_on: CHECKED_ON,
    counterparts: &[],
    pass: SKILL_PASS,
    fail: Example {
        files: &[(SKILL_PATH, LONG_LISTING)],
        config: "",
    },
};

pub const SPECS: &[RuleSpec] = &[REQUIRED, AGENT_NAME, ENUM_VALUE, LISTING];

/// Check required subagent fields and parseable Claude Code frontmatter.
pub fn check(ctx: &Context, out: &mut Vec<Finding>) {
    for file in &ctx.files {
        if !ctx.hosts.contains(CLAUDE) {
            continue;
        }
        let Some(kind) = ctx
            .discovery
            .native_alternate_kind(CLAUDE, &file.rel, file.kind)
            .or_else(|| ctx.host_reads(CLAUDE, file).then_some(file.kind))
        else {
            continue;
        };
        let frontmatter = file.frontmatter.as_ref();
        if frontmatter.is_some_and(|block| block.error.is_some()) {
            continue;
        }
        if kind == FileKind::ClaudeSubagent {
            check_subagent(file, frontmatter, out);
        }
        let Some((frontmatter, mapping)) =
            frontmatter.and_then(|block| Some((block, block.mapping.as_ref()?)))
        else {
            continue;
        };
        for row in VALUES
            .iter()
            .filter(|row| row.kinds.contains(&kind) && row.host == CLAUDE)
        {
            if let Some(finding) = check_value(file, frontmatter, mapping, row) {
                out.push(finding);
            }
        }
        if kind == FileKind::ClaudeSkill {
            check_listing(file, frontmatter, mapping, out);
        }
    }
}

/// A native Claude subagent needs both required fields and a valid identifier.
fn check_subagent(file: &CheckedFile, frontmatter: Option<&Frontmatter>, out: &mut Vec<Finding>) {
    let mapping = frontmatter.and_then(|block| block.mapping.as_ref());
    for key in ["name", "description"] {
        let finding = match mapping.and_then(|fields| fields.get(key)) {
            None => Finding::new(
                REQUIRED.rule,
                REQUIRED.default,
                &file.rel,
                format!("Claude Code skips this subagent because it is missing `{key}`"),
            ),
            Some(value) if value.as_str().is_none_or(|text| text.trim().is_empty()) => {
                Finding::new(
                    REQUIRED.rule,
                    Severity::Warning,
                    &file.rel,
                    format!("Use a non-empty string for the Claude Code subagent's `{key}`"),
                )
                .with_help(
                    "Recommendation. Claude Code does not document how it loads subagents with blank or non-string required fields.",
                )
            }
            Some(_) => continue,
        };
        out.push(
            finding
                .at(frontmatter.and_then(|block| block.key_line(key)), None)
                .for_host(CLAUDE),
        );
    }
    let Some(name) = mapping
        .and_then(|fields| fields.get("name")?.as_str())
        .filter(|name| !name.trim().is_empty())
    else {
        return;
    };
    if name.starts_with('-') || name.contains(':') || name.chars().count() > NAME_CAP {
        out.push(
            Finding::new(
                AGENT_NAME.rule,
                AGENT_NAME.default,
                &file.rel,
                format!("Claude Code skips this subagent because `name` is invalid: {name:?}"),
            )
            .at(frontmatter.and_then(|block| block.key_line("name")), None)
            .with_help(format!(
                "Use at most {NAME_CAP} characters, with no colon or leading hyphen."
            ))
            .for_host(CLAUDE),
        );
    }
}

/// Report an unexpected value at the enclosing top-level key.
fn check_value(
    file: &CheckedFile,
    frontmatter: &Frontmatter,
    mapping: &Mapping,
    row: &ValueRow,
) -> Option<Finding> {
    let value = mapping.get(row.key)?;
    let (value, key) = match row.nested {
        Some(nested) => (
            value.as_mapping()?.get(nested)?,
            format!("{}.{nested}", row.key),
        ),
        None => (value, row.key.into()),
    };
    if value
        .as_str()
        .is_some_and(|text| row.values.contains(&text))
    {
        return None;
    }
    let seen = value
        .as_str()
        .map_or_else(|| format!("{value:?}"), |text| format!("{text:?}"));
    let help = if row.key == "model" {
        "Recommendation. Verify the model alias, full model ID, or deployment name for your provider.".into()
    } else {
        format!(
            "Recommendation. Use one of the documented values: {}.",
            row.values.join(", ")
        )
    };
    let message = if row.key == "model" {
        format!("Unrecognized Claude Code alias in `{key}`: {seen}")
    } else {
        format!("Unexpected Claude Code value for `{key}`: {seen}")
    };
    Some(
        Finding::new(ENUM_VALUE.rule, ENUM_VALUE.default, &file.rel, message)
            .at(frontmatter.key_line(row.key), None)
            .with_help(format!(
                "{help} Source: {} (checked {}).",
                row.source, row.checked_on
            ))
            .for_host(row.host),
    )
}

/// Count both listing fields using the host's documented default limit.
fn check_listing(
    file: &CheckedFile,
    frontmatter: &Frontmatter,
    mapping: &Mapping,
    out: &mut Vec<Finding>,
) {
    let fields = ["description", "when_to_use"];
    let count: usize = fields
        .into_iter()
        .filter_map(|key| mapping.get(key)?.as_str())
        .map(|text| text.chars().count())
        .sum();
    if count > LISTING_CAP {
        out.push(
            Finding::new(
                LISTING.rule,
                LISTING.default,
                &file.rel,
                format!("Claude Code skill listing text is {count} characters. The default limit is {LISTING_CAP}."),
            )
            .at(
                fields.into_iter().find_map(|key| {
                    mapping.get(key)?.as_str()?;
                    frontmatter.key_line(key)
                }),
                None,
            )
            .with_help("Recommendation. Shorten `description` or `when_to_use` to avoid truncation in the skill listing.")
            .for_host(CLAUDE),
        );
    }
}
