use super::{BudgetSeverity, BudgetUnit, Disposition, PI_SUBAGENTS, all, by_id};
use crate::kind::ArtifactKind;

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
