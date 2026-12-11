//! Lint passes and their rule specs.
//!
//! Other frontmatter rules must skip files whose `frontmatter.error` is set so
//! malformed YAML yields just the parse finding.

mod yaml_parse;

use crate::context::Context;
use crate::finding::Finding;
use crate::spec::RuleSpec;

/// Collect the specs declared by each rule family.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the catalogue drives tests and the rules reference"
    )
)]
pub fn catalogue() -> Vec<&'static RuleSpec> {
    [yaml_parse::SPECS].into_iter().flatten().collect()
}

/// Run all rule families over one scan.
pub fn run(ctx: &Context) -> Vec<Finding> {
    let mut findings = Vec::new();
    yaml_parse::check(ctx, &mut findings);
    findings
}
