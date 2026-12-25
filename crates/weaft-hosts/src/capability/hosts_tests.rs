//! Contracts the filled host tables must keep.

use crate::budget::{BudgetSeverity, BudgetUnit};
use crate::capability::{
    Disposition, HostCapabilities, KindCapabilities, OmittedField, PI_SUBAGENTS, all, by_id,
};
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

#[test]
fn antigravity_compiles_only_confirmed_workspace_kinds() {
    use ArtifactKind::{Instruction, Skill, Subagent};

    let host = by_id("antigravity").expect("antigravity host must exist");
    for kind in ArtifactKind::all() {
        let cell = host.kinds.get(*kind);
        let expected = match kind {
            Instruction => Some(".agents/rules/{name}.md"),
            Skill => Some(".agents/skills/{name}/SKILL.md"),
            Subagent => Some(".agents/agents/{name}.md"),
            _ => None,
        };
        if let Some(path) = expected {
            assert_eq!(cell.disposition, Disposition::Native, "{kind:?}");
            assert_eq!(cell.layout.path_template, path);
            assert!(!cell.layout.merge);
        } else {
            assert_eq!(cell.disposition, Disposition::Drop, "{kind:?}");
        }
        if *kind == Instruction {
            let budget = cell.budget.expect("Antigravity's documented rule limit");
            assert_eq!(budget.limit, 24_000);
            assert_eq!(budget.unit, BudgetUnit::Bytes);
            assert_eq!(budget.severity, BudgetSeverity::Hard);
        } else {
            assert!(cell.budget.is_none(), "{kind:?}");
        }
    }

    assert_eq!(host.subagent_tool, Some("invoke_subagent"));
    assert!(!host.agent_supports_tools);
    assert!(!host.agent_supports_readonly);
}

#[test]
fn pi_exposes_a_separate_opt_in_capability_view() {
    let base = by_id("pi").expect("Pi host must exist");
    let extension = &PI_SUBAGENTS;
    assert_eq!(all().last().map(|host| host.id), Some("pi"));
    assert_eq!(base.id, extension.id);
    assert!(!base.supports_subagents);
    assert!(extension.supports_subagents);
    assert!(extension.agent_supports_tools);
    assert!(!extension.agent_supports_readonly);
    assert_eq!(extension.subagent_tool, Some("subagent"));
    for kind in ArtifactKind::all() {
        let base_cell = base.kinds.get(*kind);
        let extension_cell = extension.kinds.get(*kind);
        let expected = if *kind == ArtifactKind::Skill {
            Disposition::Native
        } else {
            Disposition::Drop
        };
        assert_eq!(base_cell.disposition, expected, "{kind:?}");
        if *kind == ArtifactKind::Subagent {
            assert_eq!(extension_cell.disposition, Disposition::Native);
            assert_eq!(extension_cell.layout.path_template, ".pi/agents/{name}.md");
        } else {
            assert_eq!(
                base_cell.disposition, extension_cell.disposition,
                "{kind:?}"
            );
            assert_eq!(base_cell.layout, extension_cell.layout);
        }
    }
    assert_eq!(
        base.kinds.get(ArtifactKind::Skill).layout.path_template,
        ".pi/skills/{name}/SKILL.md",
    );
}
