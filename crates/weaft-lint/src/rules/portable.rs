//! Agent Skills frontmatter checks for the opt-in portable profile.

use std::path::Path;

use serde_yaml_ng::{Mapping, Value};

use crate::config::PORTABLE;
use crate::context::{CheckedFile, Context};
use crate::discovery::FileKind;
use crate::finding::{Finding, Severity};
use crate::frontmatter::Frontmatter;
use crate::hosts::rules::{WLA001, WLA002, WLA003, WLA004, WLA005, WLA006, WLA007};
use crate::spec::{Basis, Example, RuleSpec};

/// Run examples with the profile enabled independently of native host checks.
const fn example(files: &'static [(&'static str, &'static str)]) -> Example {
    Example {
        files,
        config: "version = 1\nhosts = []\nprofiles = [\"portable\"]\n",
    }
}

const SKILL: &str = ".agents/skills/review/SKILL.md";
const VALID: Example = example(&[(
    SKILL,
    "---\nname: review\ndescription: Reviews files\n---\nReview the files.\n",
)]);
const SKILLS_API: &str =
    "https://platform.claude.com/docs/en/build-with-claude/skills-guide#creating-a-skill";
const CHECKED_ON: &str = "2026-12-12";
const ALLOWED_KEYS: &[&str] = &[
    "name",
    "description",
    "license",
    "compatibility",
    "metadata",
    "allowed-tools",
];
const NAME_LIMIT: usize = 64;
const DESCRIPTION_LIMIT: usize = 1024;
const COMPATIBILITY_LIMIT: usize = 500;

const UNKNOWN_KEY: RuleSpec = RuleSpec {
    rule: &WLA001,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "A portable skill uses a frontmatter key outside the six fields accepted by claude.ai uploads and the Skills API.",
    hosts: &[],
    source: "https://code.claude.com/docs/en/skills#using-skill-frontmatter-outside-claude-code",
    checked_on: CHECKED_ON,
    counterparts: &[],
    pass: VALID,
    fail: example(&[(
        SKILL,
        "---\nname: review\ndescription: Reviews files\nargument-hint: path\n---\nReview the files.\n",
    )]),
};
const REQUIRED: RuleSpec = RuleSpec {
    rule: &WLA002,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "A portable skill lacks a required Skills API frontmatter key, `name` or `description`.",
    hosts: &[],
    source: SKILLS_API,
    checked_on: CHECKED_ON,
    counterparts: &["WLS001"],
    pass: VALID,
    fail: example(&[(SKILL, "---\nname: review\n---\nReview the files.\n")]),
};
const NAME_FORMAT: RuleSpec = RuleSpec {
    rule: &WLA003,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "A portable skill name falls outside 1–64 ASCII lowercase letters, digits, or hyphens, or has leading, trailing, or consecutive hyphens. The reference validator applies NFKC and accepts some Unicode names.",
    hosts: &[],
    source: "https://agentskills.io/specification#name-field",
    checked_on: CHECKED_ON,
    counterparts: &["WLS002"],
    pass: VALID,
    fail: example(&[(
        ".agents/skills/re--view/SKILL.md",
        "---\nname: re--view\ndescription: Reviews files\n---\nReview the files.\n",
    )]),
};
const NAME_DIR: RuleSpec = RuleSpec {
    rule: &WLA004,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "A portable skill name differs from its parent directory. This check compares the authored strings directly.",
    hosts: &[],
    source: "https://agentskills.io/specification#name-field",
    checked_on: CHECKED_ON,
    counterparts: &[],
    pass: VALID,
    fail: example(&[(
        ".agents/skills/audit/SKILL.md",
        "---\nname: review\ndescription: Reviews files\n---\nReview the files.\n",
    )]),
};
const DESCRIPTION: RuleSpec = RuleSpec {
    rule: &WLA005,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "An empty description or one longer than 1,024 characters fails the Skills API requirement. Whitespace-only strings within the limit and non-string values warn because upload behavior is undocumented.",
    hosts: &[],
    source: SKILLS_API,
    checked_on: CHECKED_ON,
    counterparts: &[],
    pass: VALID,
    fail: example(&[(
        SKILL,
        "---\nname: review\ndescription: ''\n---\nReview the files.\n",
    )]),
};
const COMPATIBILITY: RuleSpec = RuleSpec {
    rule: &WLA006,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "A portable skill's optional compatibility value is not text or exceeds 500 characters.",
    hosts: &[],
    source: "https://agentskills.io/specification#compatibility-field",
    checked_on: CHECKED_ON,
    counterparts: &[],
    pass: VALID,
    fail: example(&[(
        SKILL,
        concat!(
            "---\nname: review\ndescription: Reviews files\ncompatibility: ",
            "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            "x\n---\nReview the files.\n",
        ),
    )]),
};

const YAML_PARSE: RuleSpec = RuleSpec {
    rule: &WLA007,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "A discovered skill's YAML frontmatter fails to parse under the portable profile. Claude skill uploads reject malformed YAML.",
    hosts: &[],
    source: "https://resources.anthropic.com/hubfs/The-Complete-Guide-to-Building-Skill-for-Claude.pdf#page=25",
    checked_on: CHECKED_ON,
    counterparts: &[],
    pass: VALID,
    fail: example(&[(
        SKILL,
        "---\nname: review\ndescription: @broken\n---\nReview the files.\n",
    )]),
};

pub const SPECS: &[RuleSpec] = &[
    UNKNOWN_KEY,
    REQUIRED,
    NAME_FORMAT,
    NAME_DIR,
    DESCRIPTION,
    COMPATIBILITY,
    YAML_PARSE,
];

/// Check all discovered skill kinds independently of the selected hosts.
pub fn check(ctx: &Context, out: &mut Vec<Finding>) {
    if !ctx.profiles.contains(PORTABLE) {
        return;
    }
    for file in &ctx.files {
        if file.reported_kind == FileKind::Prompt
            || !matches!(
                file.kind,
                FileKind::ClaudeSkill
                    | FileKind::OpencodeSkill
                    | FileKind::AgentSkill
                    | FileKind::PiSkill
            )
        {
            continue;
        }
        let frontmatter = file.frontmatter.as_ref();
        if let Some(error) = frontmatter.and_then(|fm| fm.error.as_ref()) {
            out.push(
                Finding::new(
                    YAML_PARSE.rule,
                    YAML_PARSE.default,
                    &file.rel,
                    format!("Invalid portable skill YAML frontmatter: {}", error.message),
                )
                .at(error.line, error.column)
                .with_help("Hard requirement. Fix the YAML before uploading the skill to Claude."),
            );
            continue;
        }
        let mapping = frontmatter.and_then(|fm| fm.mapping.as_ref());
        for key in ["name", "description"] {
            if mapping.is_none_or(|fields| !fields.contains_key(key)) {
                out.push(Finding::new(
                    REQUIRED.rule,
                    REQUIRED.default,
                    &file.rel,
                    format!("Portable skills require a `{key}` frontmatter key."),
                ));
            }
        }
        if let Some((frontmatter, mapping)) = frontmatter.zip(mapping) {
            check_keys(file, frontmatter, mapping, out);
            check_values(file, frontmatter, mapping, out);
        }
    }
}

/// Report each unsupported top-level key without inspecting nested metadata.
fn check_keys(file: &CheckedFile, fm: &Frontmatter, mapping: &Mapping, out: &mut Vec<Finding>) {
    for key in mapping.keys() {
        let label = match key.as_str() {
            Some(key) if ALLOWED_KEYS.contains(&key) => continue,
            Some(key) => format!("`{key}`"),
            None => format!("{key:?}"),
        };
        let line = key.as_str().and_then(|key| fm.key_line(key));
        out.push(
            Finding::new(
                UNKNOWN_KEY.rule,
                UNKNOWN_KEY.default,
                &file.rel,
                format!("Unsupported portable frontmatter key {label}."),
            )
            .at(line, None)
            .with_help("Remove this key before uploading to claude.ai or the Skills API."),
        );
    }
}

/// Check authored values separately from missing keys.
fn check_values(file: &CheckedFile, fm: &Frontmatter, mapping: &Mapping, out: &mut Vec<Finding>) {
    if let Some(name) = mapping.get("name") {
        check_name(file, fm, name, out);
    }
    if let Some(description) = mapping.get("description") {
        check_description(file, fm, description, out);
    }
    if let Some(compatibility) = mapping.get("compatibility") {
        if compatibility
            .as_str()
            .is_none_or(|text| text.chars().count() > COMPATIBILITY_LIMIT)
        {
            out.push(
                Finding::new(
                    COMPATIBILITY.rule,
                    COMPATIBILITY.default,
                    &file.rel,
                    format!("`compatibility` must be text of at most {COMPATIBILITY_LIMIT} characters."),
                )
                .at(fm.key_line("compatibility"), None)
                .with_help("Recommendation from the Agent Skills specification. Summarize the environment requirements."),
            );
        }
    }
}

/// Grade documented length failures separately from value advice.
fn check_description(file: &CheckedFile, fm: &Frontmatter, value: &Value, out: &mut Vec<Finding>) {
    let (severity, help) = match value.as_str() {
        Some(text) if text.is_empty() || text.chars().count() > DESCRIPTION_LIMIT => (
            DESCRIPTION.default,
            "Hard requirement. The Skills API requires a non-empty description within the character limit.",
        ),
        Some(text) if !text.trim().is_empty() => return,
        _ => (
            Severity::Warning,
            "Recommendation. Use a string with visible text. The Skills API does not document how it handles whitespace-only or non-string descriptions.",
        ),
    };
    out.push(
        Finding::new(
            DESCRIPTION.rule,
            severity,
            &file.rel,
            format!(
                "`description` must be non-empty text of at most {DESCRIPTION_LIMIT} characters."
            ),
        )
        .at(fm.key_line("description"), None)
        .with_help(help),
    );
}

/// Check the ASCII spelling and its correspondence to the authored directory.
fn check_name(file: &CheckedFile, fm: &Frontmatter, value: &Value, out: &mut Vec<Finding>) {
    let name = value.as_str();
    let line = fm.key_line("name");
    if name.is_none_or(|name| !valid_name(name)) {
        out.push(
            Finding::new(
                NAME_FORMAT.rule,
                NAME_FORMAT.default,
                &file.rel,
                format!("`name` must use 1–{NAME_LIMIT} lowercase ASCII letters, digits, or hyphens, with no leading, trailing, or consecutive hyphens."),
            )
            .at(line, None)
            .with_help("Recommendation. This profile checks ASCII spelling as authored. The reference skills-ref validator applies NFKC and accepts some Unicode names."),
        );
    }
    if let Some((name, dir)) = name.zip(file.abs.parent().and_then(Path::file_name)) {
        if name != dir {
            out.push(
                Finding::new(
                    NAME_DIR.rule,
                    NAME_DIR.default,
                    &file.rel,
                    format!(
                        "Skill name `{name}` differs from its parent directory `{}`.",
                        dir.to_string_lossy()
                    ),
                )
                .at(line, None)
                .with_help("Recommendation. Use matching spellings for portability. The reference skills-ref validator compares names after NFKC normalization."),
            );
        }
    }
}

/// Match the portable ASCII subset without Unicode normalization.
fn valid_name(name: &str) -> bool {
    (1..=NAME_LIMIT).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}
