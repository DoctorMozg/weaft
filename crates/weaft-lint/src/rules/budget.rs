//! Heuristic body token budgets for installed files.

use crate::context::{CheckedFile, Context};
use crate::finding::{Finding, Severity};
use crate::hosts::{budget_kind, count_tokens, rules::WLB005, token_budget};
use crate::spec::{Basis, Example, RuleSpec};

const EXAMPLE_PATH: &str = ".cursor/rules/review.mdc";

// Each " a" is one cl100k_base token, so this body exceeds Cursor's budget.
const LONG_EXAMPLE_BYTES: [u8; 14_000] = {
    let mut body = [b' '; 14_000];
    let mut index = 1;
    while index < body.len() {
        body[index] = b'a';
        index += 2;
    }
    body
};
const LONG_EXAMPLE: &str = match std::str::from_utf8(&LONG_EXAMPLE_BYTES) {
    Ok(body) => body,
    Err(_) => panic!("budget example must be ASCII"),
};

const HOST_TOKEN_BUDGET: RuleSpec = RuleSpec {
    rule: &WLB005,
    basis: Basis::Heuristic,
    default: Severity::Warning,
    trigger: "A file body exceeds the weaft token budget for its kind and a selected host that reads it. Counts use an approximate tokenizer.",
    hosts: &["claude-code", "cursor"],
    source: "crates/weaft-hosts/src/capability.rs (skill token budgets, ADR-0005)",
    checked_on: "2026-12-12",
    counterparts: &["WLB001", "WLB002"],
    pass: Example {
        files: &[(EXAMPLE_PATH, "Review the changes.\n")],
        config: "",
    },
    fail: Example {
        files: &[(EXAMPLE_PATH, LONG_EXAMPLE)],
        config: "",
    },
};

pub const SPECS: &[RuleSpec] = &[HOST_TOKEN_BUDGET];

/// Warn when an applicable reader's token budget is exceeded.
pub fn check(ctx: &Context, out: &mut Vec<Finding>) {
    for file in &ctx.files {
        let Some(kind) = budget_kind(file.kind) else {
            continue;
        };
        for &host in &ctx.hosts {
            if !ctx.host_reads(host, file) {
                continue;
            }
            let Some(budget) = token_budget(host, kind) else {
                continue;
            };
            let count = count_tokens(body(file), budget.tokenizer);
            let limit = budget.limit;
            if count > limit {
                let percent = count as f64 / limit as f64 * 100.0;
                out.push(
                    Finding::new(
                        HOST_TOKEN_BUDGET.rule,
                        HOST_TOKEN_BUDGET.default,
                        &file.rel,
                        format!("{count}/{limit} tokens ({percent:.0}%) over the {host} budget"),
                    )
                    .with_help(format!(
                        "This weaft budget is heuristic. Token counts use {} as an approximation.",
                        budget.tokenizer_name()
                    ))
                    .for_host(host),
                );
            }
        }
    }
}

/// Use the parsed YAML length to skip both fences without normalizing body line endings.
pub(super) fn body(file: &CheckedFile) -> &str {
    let Some(frontmatter) = &file.frontmatter else {
        return &file.contents;
    };
    let (_, yaml_and_body) = file
        .contents
        .split_once('\n')
        .expect("parsed frontmatter has an opening fence line");
    yaml_and_body[frontmatter.raw.len()..]
        .split_once('\n')
        .map_or("", |(_, body)| body)
}
