//! Lint passes and their rule specs.
//!
//! Other frontmatter rules must skip files whose `frontmatter.error` is set so
//! malformed YAML yields just the parse finding.

mod budget;
mod codex;
mod host_keys;
mod portable;
mod prompt;
mod schema;
mod shadowing;
pub mod tables;
mod yaml_parse;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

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
    [
        yaml_parse::SPECS,
        codex::SPECS,
        schema::SPECS,
        host_keys::SPECS,
        shadowing::SPECS,
        budget::SPECS,
        portable::SPECS,
        prompt::SPECS,
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Run all rule families over one scan.
pub fn run(ctx: &Context, cwd: &Path, inputs: &[PathBuf]) -> (Vec<Finding>, BTreeSet<String>) {
    let mut findings = Vec::new();
    yaml_parse::check(ctx, &mut findings);
    schema::check(ctx, &mut findings);
    host_keys::check(ctx, &mut findings);
    shadowing::check(ctx, &mut findings);
    budget::check(ctx, &mut findings);
    portable::check(ctx, &mut findings);
    prompt::check(ctx, &mut findings);
    let fallbacks = codex::check(ctx, cwd, inputs, &mut findings);
    (findings, fallbacks)
}
