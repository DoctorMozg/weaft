//! `merge_and_check`: deterministic merge + hard-byte enforcement.
//!
//! Inline because the CLI is a binary-only crate.

use super::{TaggedSpec, merge_and_check};
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::emit::EmittedSpec;
use weaft_hosts::budget::{Budget, BudgetSeverity, BudgetUnit};
use weaft_hosts::sourcemap::SourceEntry;

/// The one concrete hard-byte cell ADR-0005 requires: Codex's merged `AGENTS.md` silently
/// truncates past ~32 KiB. Attached to a merged item, it drives the `merge_and_check` byte
/// check (this is the exact `Budget` the codex Instruction cell carries).
fn codex_hard_byte_budget() -> Budget {
    Budget {
        limit: 32_768,
        unit: BudgetUnit::Bytes,
        severity: BudgetSeverity::Hard,
        source: "Codex AGENTS.md ~32 KiB cap (ADR-0005)",
    }
}

/// Build one merge input: a spec at `path` with `contents` and `merge=true`, tagged with an
/// optional budget and the host id used in any overflow diagnostic.
fn item(path: &str, contents: &str, budget: Option<Budget>, host_id: &'static str) -> TaggedSpec {
    TaggedSpec {
        spec: EmittedSpec {
            relative_path: PathBuf::from(path),
            contents: contents.to_string(),
            merge: true,
            plugin: None,
        },
        budget,
        host_id,
        source: Some(SourceEntry {
            artifact: "demo".to_owned(),
            kind: "instruction".to_owned(),
            source_path: "instructions/demo.md".to_owned(),
        }),
    }
}

/// A non-merging (standalone) spec — for paths that never concatenate.
fn standalone(
    path: &str,
    contents: &str,
    budget: Option<Budget>,
    host_id: &'static str,
) -> TaggedSpec {
    let mut tagged = item(path, contents, budget, host_id);
    tagged.spec.merge = false;
    tagged
}

/// A merged section tagged with `plugin`.
fn tagged(
    path: &str,
    contents: &str,
    plugin: &str,
    budget: Option<Budget>,
    host_id: &'static str,
) -> TaggedSpec {
    let mut tagged = item(path, contents, budget, host_id);
    tagged.spec.plugin = Some(plugin.to_owned());
    tagged
}

#[test]
fn fences_count_against_codex_cap() {
    // Plugin `p` adds 61 + 2 × 1 = 63 fence bytes around a section ending in a newline.
    let fits = format!("{}\n", "a".repeat(32_704));
    let (merged, diags) = merge_and_check(vec![tagged(
        "AGENTS.md",
        &fits,
        "p",
        Some(codex_hard_byte_budget()),
        "codex",
    )]);
    assert_eq!(merged[Path::new("AGENTS.md")].contents.len(), 32_768);
    assert!(diags.iter().all(|d| !d.is_error()), "got: {diags:?}");

    let over = format!("{}\n", "a".repeat(32_705));
    let (_, diags) = merge_and_check(vec![tagged(
        "AGENTS.md",
        &over,
        "p",
        Some(codex_hard_byte_budget()),
        "codex",
    )]);
    let errors: Vec<&Diagnostic> = diags.iter().filter(|d| d.is_error()).collect();
    assert_eq!(errors.len(), 1, "got: {diags:?}");
    assert!(
        errors[0].message.contains("1 bytes over"),
        "over by exactly one byte; got: {}",
        errors[0].message
    );

    let (_, diags) = merge_and_check(vec![item(
        "AGENTS.md",
        &over,
        Some(codex_hard_byte_budget()),
        "codex",
    )]);
    assert!(
        diags.iter().all(|d| !d.is_error()),
        "the same section untagged carries no fence; got: {diags:?}"
    );
}

#[test]
fn standalone_plugin_files_are_never_fenced() {
    let mut spec = standalone("skills/s/SKILL.md", "body\n", None, "claude-code");
    spec.spec.plugin = Some("alpha".to_owned());
    let (merged, _) = merge_and_check(vec![spec]);
    assert_eq!(merged[Path::new("skills/s/SKILL.md")].contents, b"body\n");
}

#[test]
fn two_merge_sections_join_with_a_single_newline() {
    // Two `merge=true` specs sharing `AGENTS.md` must concatenate into one entry, joined by a
    // single `\n` — byte-identical to the v1 `merge()` behavior (push(b'\n') between sections).
    let items = vec![
        item("AGENTS.md", "first section", None, "agents-md"),
        item("AGENTS.md", "second section", None, "agents-md"),
    ];

    let (merged, diags) = merge_and_check(items);

    let body = merged
        .get(Path::new("AGENTS.md"))
        .expect("the two sections must merge into one AGENTS.md entry");
    assert_eq!(
        std::str::from_utf8(&body.contents).expect("merged AGENTS.md is utf-8"),
        "first section\nsecond section",
        "merged sections must join with exactly one newline (v1 merge parity)",
    );
    assert_eq!(
        merged.len(),
        1,
        "both sections share one path, so exactly one merged file results",
    );
    assert!(
        diags.iter().all(|d| !d.is_error()),
        "a small merged file must produce no error diagnostics",
    );
}

#[test]
fn codex_instruction_over_32kib_is_a_blocking_error_naming_the_host() {
    // A codex Instruction merged `AGENTS.md` whose final contents exceed the
    // 32_768-byte hard cap must yield a BLOCKING error diagnostic even without `--strict`
    // (the cell's budget is Hard). The message must name `codex` and mention silent
    // truncation. Author the fixture with a 40_000-byte body (> 32_768) through the codex
    // Instruction cell's byte budget.
    let big_body = "x".repeat(40_000);
    let items = vec![item(
        "AGENTS.md",
        &big_body,
        Some(codex_hard_byte_budget()),
        "codex",
    )];

    let (merged, diags) = merge_and_check(items);

    // The merged file is still produced (the byte check reports, it does not drop the file).
    let body = merged
        .get(Path::new("AGENTS.md"))
        .expect("the oversized instruction file is still merged (the check only reports)");
    assert_eq!(
        body.contents.len(),
        40_000,
        "the final merged size is the body length the byte budget is checked against",
    );

    let errors: Vec<&Diagnostic> = diags.iter().filter(|d| d.is_error()).collect();
    assert_eq!(
        errors.len(),
        1,
        "an over-budget hard-byte file must yield exactly one blocking error, got: {diags:?}",
    );
    let err = errors[0];
    // Blocking without --strict: it is an Error-severity diagnostic (Hard budget always bites).
    assert!(
        err.is_error(),
        "a Hard byte overflow must be an error even without --strict",
    );

    // The message must name the host and mention silent truncation (ADR-0005 wording).
    let haystack = format!(
        "{} {}",
        err.message,
        err.help.as_deref().unwrap_or_default()
    );
    assert!(
        haystack.contains("codex"),
        "the byte-overflow diagnostic must name the host `codex`; got: {haystack:?}",
    );
    assert!(
        haystack.to_lowercase().contains("truncat"),
        "the diagnostic must mention silent truncation; got: {haystack:?}",
    );
}

#[test]
fn merged_file_under_the_hard_budget_yields_no_error() {
    // A codex Instruction merged file comfortably under 32_768 bytes must produce no error —
    // the hard-byte check fires only on overflow (boundary symmetry with the overflow test).
    let small_body = "x".repeat(1_024);
    let items = vec![item(
        "AGENTS.md",
        &small_body,
        Some(codex_hard_byte_budget()),
        "codex",
    )];

    let (merged, diags) = merge_and_check(items);

    assert!(
        merged.contains_key(Path::new("AGENTS.md")),
        "the under-budget file must still be emitted",
    );
    assert!(
        diags.iter().all(|d| !d.is_error()),
        "a file under the hard byte budget must produce no error, got: {diags:?}",
    );
}

#[test]
fn two_codex_sections_overflow_only_on_their_combined_size() {
    // The byte check applies to the FINAL merged size, not per-section: two codex sections that
    // are each under the cap but together exceed it must still trip the hard-byte error. This
    // pins that `check_bytes` runs AFTER merging (ADR-0001 ordering), not before.
    let half = "x".repeat(20_000); // 20_000 each, 40_000 + 1 newline joined > 32_768
    let items = vec![
        item("AGENTS.md", &half, Some(codex_hard_byte_budget()), "codex"),
        item("AGENTS.md", &half, Some(codex_hard_byte_budget()), "codex"),
    ];

    let (_merged, diags) = merge_and_check(items);

    assert_eq!(
        diags.iter().filter(|d| d.is_error()).count(),
        1,
        "the combined merged size (~40 KiB) must trip exactly one hard-byte error",
    );
}

#[test]
fn crlf_contents_normalize_to_lf_in_the_merged_output() {
    // C-DETERMINISM: `merge_and_check` normalizes line endings to `\n` in the final output, so
    // a CRLF-bearing body emits with LF only (determinism regardless of authoring platform).
    let items = vec![standalone(
        "skills/demo/SKILL.md",
        "line one\r\nline two\r\n",
        None,
        "claude-code",
    )];

    let (merged, _diags) = merge_and_check(items);

    let body = merged
        .get(Path::new("skills/demo/SKILL.md"))
        .expect("the standalone file must be present in the merged map");
    let text = std::str::from_utf8(&body.contents).expect("merged file is utf-8");
    assert!(
        !text.contains('\r'),
        "merge_and_check must normalize CRLF to LF; got carriage returns in: {text:?}",
    );
    assert_eq!(
        text, "line one\nline two\n",
        "CRLF must become LF byte-for-byte in the emitted output",
    );
}
