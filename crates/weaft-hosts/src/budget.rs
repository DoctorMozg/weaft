//! Budgets in tokens (rendered body, approximate, ADR-0005) or bytes (final merged file).
//! A soft budget advises; a hard one always blocks, as the host would silently truncate.

use crate::tokens::{self, Tokenizer};
use serde::Serialize;

/// The axis a budget is measured along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetUnit {
    /// Count tokens in the rendered body with this (approximate) tokenizer.
    Tokens(Tokenizer),
    /// Count bytes of the final emitted file.
    Bytes,
}

/// How hard a budget bites when exceeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetSeverity {
    /// Advisory: only blocks the build under `--strict`.
    Soft,
    /// Always blocks: the host truncates silently past the cap.
    Hard,
}

/// A single budget cell on the capability matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Budget {
    pub limit: usize,
    pub unit: BudgetUnit,
    pub severity: BudgetSeverity,
    /// Documented origin of the limit, e.g. `"weaft heuristic"` or an ADR citation.
    pub source: &'static str,
}

impl Budget {
    /// Check a rendered body against a token budget. Returns `None` (no opinion) unless the
    /// unit is [`BudgetUnit::Tokens`] — byte budgets are checked via [`Budget::check_bytes`].
    #[must_use]
    pub fn check_tokens(&self, body: &str) -> Option<BudgetViolation> {
        let BudgetUnit::Tokens(tokenizer) = self.unit else {
            return None;
        };
        let actual = tokens::count(body, tokenizer);
        self.violation(actual)
    }

    /// Check a final emitted file size against a byte budget. Returns `None` unless the unit
    /// is [`BudgetUnit::Bytes`] — token budgets are checked via [`Budget::check_tokens`].
    #[must_use]
    pub fn check_bytes(&self, emitted_bytes: usize) -> Option<BudgetViolation> {
        if self.unit != BudgetUnit::Bytes {
            return None;
        }
        self.violation(emitted_bytes)
    }

    /// Build a violation iff `actual` is strictly over the limit (exactly at the limit is
    /// within budget). Carries the cell's unit, severity, and source verbatim.
    fn violation(&self, actual: usize) -> Option<BudgetViolation> {
        let over_by = actual.checked_sub(self.limit)?;
        if over_by == 0 {
            return None;
        }
        Some(BudgetViolation {
            over_by,
            limit: self.limit,
            actual,
            unit: self.unit,
            severity: self.severity,
            source: self.source,
        })
    }
}

/// A budget that was exceeded, carrying enough context to report it without re-deriving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetViolation {
    pub over_by: usize,
    pub limit: usize,
    pub actual: usize,
    pub unit: BudgetUnit,
    pub severity: BudgetSeverity,
    pub source: &'static str,
}

impl BudgetViolation {
    /// Whether this violation should fail the build: a `Hard` violation always blocks; a
    /// `Soft` one blocks only when the caller passes `strict`.
    #[must_use]
    pub fn is_blocking(&self, strict: bool) -> bool {
        self.severity == BudgetSeverity::Hard || strict
    }
}

#[cfg(test)]
#[path = "budget_tests.rs"]
mod tests;
