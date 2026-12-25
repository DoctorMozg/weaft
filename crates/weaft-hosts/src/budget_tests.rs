use super::*;
// `Tokenizer` already exists in the capability matrix — token budgets carry it so they
// stay labeled approximate at the type level (C-BUDGET-HONESTY).
use crate::capability::Tokenizer;

/// A soft token budget the rendered body can overflow. `source` records the documented
/// origin of the limit (here, a weaft heuristic).
fn soft_token_budget() -> Budget {
    Budget {
        limit: 8_000,
        unit: BudgetUnit::Tokens(Tokenizer::Cl100kBase),
        severity: BudgetSeverity::Soft,
        source: "weaft heuristic",
    }
}

/// The one concrete hard-byte cell ADR-0005 requires: Codex's merged AGENTS.md
/// silently truncates past ~32 KiB.
fn hard_byte_budget() -> Budget {
    Budget {
        limit: 32_768,
        unit: BudgetUnit::Bytes,
        severity: BudgetSeverity::Hard,
        source: "Codex AGENTS.md ~32 KiB cap (ADR-0005)",
    }
}

#[test]
fn soft_overflow_is_blocking_only_under_strict() {
    // A soft violation is advisory by default; --strict promotes it to blocking.
    let violation = BudgetViolation {
        over_by: 100,
        limit: 8_000,
        actual: 8_100,
        unit: BudgetUnit::Tokens(Tokenizer::Cl100kBase),
        severity: BudgetSeverity::Soft,
        source: "weaft heuristic",
    };
    assert!(
        !violation.is_blocking(false),
        "soft overflow must not block a non-strict run",
    );
    assert!(
        violation.is_blocking(true),
        "soft overflow must block under --strict",
    );
}

#[test]
fn hard_overflow_is_always_blocking() {
    // A hard violation blocks regardless of strictness (the host truncates silently).
    let violation = BudgetViolation {
        over_by: 7_232,
        limit: 32_768,
        actual: 40_000,
        unit: BudgetUnit::Bytes,
        severity: BudgetSeverity::Hard,
        source: "Codex AGENTS.md ~32 KiB cap (ADR-0005)",
    };
    assert!(
        violation.is_blocking(false),
        "hard overflow must block even without --strict",
    );
    assert!(
        violation.is_blocking(true),
        "hard overflow must also block under --strict",
    );
}

#[test]
fn check_tokens_under_budget_is_none() {
    // A tiny body cannot exceed an 8000-token soft limit.
    assert!(
        soft_token_budget()
            .check_tokens("just a few words")
            .is_none()
    );
}

#[test]
fn check_bytes_under_budget_is_none() {
    assert!(hard_byte_budget().check_bytes(1_024).is_none());
}

#[test]
fn check_bytes_reports_exact_overflow() {
    // 40_000 against a 32_768 hard-byte cap overflows by exactly 7_232 bytes, and the
    // resulting violation carries the cell's severity, unit, and source verbatim.
    let budget = hard_byte_budget();
    let violation = budget
        .check_bytes(40_000)
        .expect("40_000 bytes overflows the 32_768 hard cap");
    assert_eq!(violation.over_by, 7_232);
    assert_eq!(violation.limit, 32_768);
    assert_eq!(violation.actual, 40_000);
    assert_eq!(violation.severity, BudgetSeverity::Hard);
    assert!(
        violation.is_blocking(false),
        "the reported byte violation must be blocking",
    );
}

#[test]
fn check_bytes_at_the_limit_is_none() {
    // Exactly at the limit is not an overflow (boundary).
    assert!(hard_byte_budget().check_bytes(32_768).is_none());
}
