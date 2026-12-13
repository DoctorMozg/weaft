//! Advisory lint checks for explicit prompt files.

use super::budget::body;
use crate::context::{CheckedFile, Context};
use crate::discovery::FileKind;
use crate::finding::{Finding, Severity};
use crate::hosts::{
    Cl100kBase, count_tokens,
    rules::{WLM001, WLM002},
};
use crate::spec::{Basis, Example, RuleSpec};

const EXAMPLE_PATH: &str = "prompts/review.md";
const CLEAN: Example = Example {
    files: &[(
        EXAMPLE_PATH,
        "---\ntitle: Review\n---\nReview the changes.\n",
    )],
    config: "",
};
const TOKEN_LIMIT: usize = 5_000;

// Each " a" is one cl100k_base token.
const OVERSIZED_BYTES: [u8; (TOKEN_LIMIT + 1) * 2] = {
    let mut body = [b' '; (TOKEN_LIMIT + 1) * 2];
    let mut index = 1;
    while index < body.len() {
        body[index] = b'a';
        index += 2;
    }
    body
};
const OVERSIZED: &str = match std::str::from_utf8(&OVERSIZED_BYTES) {
    Ok(body) => body,
    Err(_) => panic!("prompt size example must be ASCII"),
};

const PARSE: RuleSpec = RuleSpec {
    rule: &WLM001,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "An explicit prompt file has a leading YAML frontmatter block that fails to parse.",
    hosts: &[],
    source: "docs/decisions/0011-standalone-weaft-lint-cli.md (D4, D8)",
    checked_on: "2026-12-12",
    counterparts: &[],
    pass: CLEAN,
    fail: Example {
        files: &[(
            EXAMPLE_PATH,
            "---\ntitle: @review\n---\nReview the changes.\n",
        )],
        config: "",
    },
};

const SIZE: RuleSpec = RuleSpec {
    rule: &WLM002,
    basis: Basis::Heuristic,
    default: Severity::Warning,
    trigger: "An explicit prompt body exceeds 5,000 tokens using cl100k_base as an approximation.",
    hosts: &[],
    source: "https://agentskills.io/specification#progressive-disclosure",
    checked_on: "2026-12-12",
    counterparts: &[],
    pass: CLEAN,
    fail: Example {
        files: &[(EXAMPLE_PATH, OVERSIZED)],
        config: "",
    },
};

pub const SPECS: &[RuleSpec] = &[PARSE, SIZE];

/// Check prompts independently of host and profile selection.
pub fn check(ctx: &Context, out: &mut Vec<Finding>) {
    for file in ctx
        .files
        .iter()
        .filter(|file| file.reported_kind == FileKind::Prompt)
    {
        check_frontmatter(file, out);

        let count = count_tokens(body(file), Cl100kBase);
        if count > TOKEN_LIMIT {
            out.push(
                Finding::new(
                    SIZE.rule,
                    SIZE.default,
                    &file.rel,
                    format!("Prompt body is {count} tokens and exceeds the {TOKEN_LIMIT}-token advisory threshold"),
                )
                .with_help(
                    "This threshold is a heuristic. Token counts use cl100k_base as an approximation.",
                ),
            );
        }
    }
}

/// Use the parser's file-relative location for malformed prompt YAML.
fn check_frontmatter(file: &CheckedFile, out: &mut Vec<Finding>) {
    let Some(error) = file
        .frontmatter
        .as_ref()
        .and_then(|frontmatter| frontmatter.error.as_ref())
    else {
        return;
    };
    out.push(
        Finding::new(
            PARSE.rule,
            PARSE.default,
            &file.rel,
            format!("Invalid YAML frontmatter: {}", error.message),
        )
        .at(error.line, error.column)
        .with_help("Recommendation. Fix the YAML if the prompt uses this metadata."),
    );
}
