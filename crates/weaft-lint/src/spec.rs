//! Rule evidence and executable examples for the catalogue.

use crate::finding::Severity;
use crate::hosts::rules::Rule;

/// Evidence supporting a rule's default severity.
pub enum Basis {
    Hard,
    #[expect(dead_code, reason = "available to rules with a recommendation default")]
    Recommendation,
    #[expect(dead_code, reason = "available to rules based on heuristics")]
    Heuristic,
}

/// Files and optional config for a standalone lint run.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "examples run in the catalogue tests")
)]
pub struct Example {
    /// Root-relative filename and contents.
    pub files: &'static [(&'static str, &'static str)],
    /// Optional `weaft-lint.toml` contents.
    pub config: &'static str,
}

/// The evidence, behavior and examples associated with a registry rule.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the catalogue tests verify and publish rule metadata"
    )
)]
pub struct RuleSpec {
    pub rule: &'static Rule,
    pub basis: Basis,
    pub default: Severity,
    pub trigger: &'static str,
    pub hosts: &'static [&'static str],
    pub source: &'static str,
    pub checked_on: &'static str,
    pub counterparts: &'static [&'static str],
    pub pass: Example,
    pub fail: Example,
}
