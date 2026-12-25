//! Lint passes and their rule specs.
//!
//! Other frontmatter rules must skip files whose `frontmatter.error` is set so
//! malformed YAML yields just the parse finding.

mod budget;
mod codex;
mod content;
mod guidelines;
mod hooks;
mod host_keys;
mod markdown_files;
mod plain_files;
mod plugins;
mod portable;
mod prompt;
mod references;
mod schema;
mod shadowing;
pub mod tables;
mod tools;
mod yaml_parse;

pub(crate) use guidelines::authored_companions;
pub(crate) use markdown_files::authored;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::context::Context;
use crate::finding::Finding;
use crate::hosts::rules::{WLA007, WLS004, WLS010};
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
        content::SPECS,
        tools::SPECS,
        references::SPECS,
        guidelines::SPECS,
        hooks::SPECS,
        plugins::SPECS,
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Run all rule families over one scan.
pub fn run(ctx: &Context, cwd: &Path, inputs: &[PathBuf]) -> (Vec<Finding>, BTreeSet<String>) {
    let mut findings = common(ctx);
    let fallbacks = codex::check(ctx, cwd, inputs, &mut findings);
    (findings, fallbacks)
}

pub(crate) fn run_embedded(ctx: &Context) -> Vec<Finding> {
    let mut findings = Vec::new();
    schema::check(ctx, &mut findings);
    host_keys::check(ctx, &mut findings);
    portable::check(ctx, &mut findings);
    extended(ctx, &mut findings);
    findings.retain(|finding| finding.rule().runs_in_compiler());
    findings
}

fn common(ctx: &Context) -> Vec<Finding> {
    let mut findings = Vec::new();
    yaml_parse::check(ctx, &mut findings);
    schema::check(ctx, &mut findings);
    host_keys::check(ctx, &mut findings);
    shadowing::check(ctx, &mut findings);
    budget::check(ctx, &mut findings);
    portable::check(ctx, &mut findings);
    prompt::check(ctx, &mut findings);
    extended(ctx, &mut findings);
    findings
}

fn extended(ctx: &Context, findings: &mut Vec<Finding>) {
    let first_extended = findings.len();
    markdown_files::check(ctx, findings);
    let specific: BTreeSet<_> = findings[first_extended..]
        .iter()
        .filter(|finding| finding.rule() == &WLS010)
        .map(|finding| finding.path.clone())
        .collect();
    if !specific.is_empty() {
        findings.retain(|finding| {
            ![&WLS004, &WLA007].contains(&finding.rule()) || !specific.contains(&finding.path)
        });
    }
    hooks::check(ctx, findings);
    plugins::check(ctx, findings);
}
