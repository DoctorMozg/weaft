//! Kind-scoped capability matrix population across the five hosts.
//!
//! These tests assert the *populated* `kinds: KindCapabilitiesTable` on each host const —
//! the per-`(host, kind)` cells (disposition, layout, format, field-map with `FieldSource`,
//! budget) that v1 hardcoded in the backends. Every host const populates all nine cells.

use super::*;
use crate::budget::{BudgetSeverity, BudgetUnit};
use crate::kind::ArtifactKind;

/// Resolve a single `(host, kind)` cell off the populated matrix table.
fn cell(host: &HostCapabilities, kind: ArtifactKind) -> &KindCapabilities {
    host.kinds.get(kind)
}

#[test]
fn only_opencode_and_codex_subagents_omit_is_background_on_purpose() {
    // ADR-0014 §1 cond. 4 / ADR-0015 §3: only these two cells drop `is_background` on
    // purpose; claude-code now emits it, and every other cell has nothing to excuse.
    let expected: [(&str, &str); 2] = [
        ("opencode", "https://opencode.ai/docs/agents/"),
        (
            "codex",
            "https://learn.chatgpt.com/docs/agent-configuration/subagents",
        ),
    ];
    for host in all() {
        for kind in ArtifactKind::all() {
            let omitted = cell(host, *kind).omitted_on_purpose;
            let source = expected
                .iter()
                .find(|(id, _)| *kind == ArtifactKind::Subagent && *id == host.id)
                .map(|(_, source)| *source);
            match source {
                Some(source) => assert_eq!(
                    omitted,
                    [OmittedField {
                        key: "is_background",
                        source,
                        checked_on: "2026-12-10",
                    }],
                    "{} {kind:?} must omit exactly is_background",
                    host.id,
                ),
                None => assert!(
                    omitted.is_empty(),
                    "{} {kind:?} must omit nothing on purpose, got {omitted:?}",
                    host.id,
                ),
            }
        }
    }
}

#[test]
fn codex_instruction_cell_carries_the_hard_byte_budget() {
    // The one concrete hard-byte cell ADR-0005 requires. Codex's merged AGENTS.md
    // instruction file carries a 32_768-byte HARD budget (it truncates silently past ~32KiB).
    let codex = by_id("codex").unwrap();
    let instruction = cell(codex, ArtifactKind::Instruction);

    let budget = instruction
        .budget
        .expect("codex Instruction cell must carry a hard byte budget");
    assert_eq!(
        budget.unit,
        BudgetUnit::Bytes,
        "codex instruction budget is measured in bytes"
    );
    assert_eq!(
        budget.severity,
        BudgetSeverity::Hard,
        "codex instruction budget is hard"
    );
    assert_eq!(
        budget.limit, 32_768,
        "codex AGENTS.md cap is 32 KiB (ADR-0005)"
    );
}
