use crate::test_support::artifact;
use weaft_hosts::capability::{
    self, Disposition, FieldMap, HostCapabilities, KindCapabilities, KindCapabilitiesTable, Layout,
    PluginCell,
};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::serfmt::SerFormat;

use crate::pipeline::resolve::{Placement, Resolved, Scope, resolve};

/// A `Native` placeholder cell for `kind` — a synthetic fold *target* the resolver must
/// land on. Layout/format are inert; only the disposition and kind are read by `resolve`.
fn native_cell(kind: ArtifactKind) -> KindCapabilities {
    KindCapabilities {
        kind,
        disposition: Disposition::Native,
        layout: Layout {
            path_template: "skills/{name}/SKILL.md",
            merge: false,
        },
        format: SerFormat::YamlFrontmatterMarkdown,
        frontmatter_dialect: None,
        field_map: FieldMap(&[]),
        budget: None,
        omitted_on_purpose: &[],
        plugin: PluginCell::DROP,
    }
}

/// A cell for `kind` that folds into `into` (synthetic — the real matrix has no fold cells).
fn fold_cell(kind: ArtifactKind, into: ArtifactKind) -> KindCapabilities {
    KindCapabilities {
        kind,
        disposition: Disposition::Fold { into },
        layout: Layout {
            path_template: "",
            merge: true,
        },
        format: SerFormat::PlainMarkdown,
        frontmatter_dialect: None,
        field_map: FieldMap(&[]),
        budget: None,
        omitted_on_purpose: &[],
        plugin: PluginCell::DROP,
    }
}

/// Clone a real host const and overwrite individual kind cells, so a synthetic fold matrix
/// can be fed to the *real* `resolve` function (the only honest way to exercise fold logic,
/// since no shipped host currently folds). `HostCapabilities` is `Clone`.
fn host_with_cells(base: &HostCapabilities, overrides: &[KindCapabilities]) -> HostCapabilities {
    let mut host = base.clone();
    let mut cells = host.kinds.0;
    for cell in overrides {
        cells[cell.kind.index()] = *cell;
    }
    host.kinds = KindCapabilitiesTable(cells);
    host
}

#[test]
fn claude_code_subagent_resolves_native_with_subagent_effective_kind() {
    // A real-matrix native cell: claude-code represents subagents natively, so a Subagent
    // artifact resolves Native and keeps Subagent as its effective (emitted) kind.
    let claude = capability::by_id("claude-code").expect("claude-code host must exist");
    let art = artifact(ArtifactKind::Subagent, "code-reviewer");

    let resolved: Resolved = resolve(&art, claude, Scope::Project);

    assert_eq!(
        resolved.disposition,
        Disposition::Native,
        "claude-code Subagent must resolve Native",
    );
    assert_eq!(
        resolved.effective_kind,
        ArtifactKind::Subagent,
        "a native Subagent keeps Subagent as its effective kind",
    );
    // The resolved cell must be the Subagent cell on this host (Native, not a fold target).
    assert_eq!(resolved.cell.kind, ArtifactKind::Subagent);
    assert_eq!(resolved.cell.disposition, Disposition::Native);
}

#[test]
fn agents_md_subagent_resolves_drop() {
    // agents-md has no subagent primitive, so a Subagent artifact resolves Drop (the driver
    // and lint turn this into a warning rather than a file).
    let agents_md = capability::by_id("agents-md").expect("agents-md host must exist");
    let art = artifact(ArtifactKind::Subagent, "code-reviewer");

    let resolved = resolve(&art, agents_md, Scope::Project);

    assert_eq!(
        resolved.disposition,
        Disposition::Drop,
        "agents-md cannot represent subagents — resolve must yield Drop",
    );
}

#[test]
fn claude_code_settings_resolves_native_no_drop() {
    // A declared, natively-supported singleton (claude-code Settings) resolves Native
    // — it must NOT drop. This is the regression guard against the drop-warning flood.
    let claude = capability::by_id("claude-code").expect("claude-code host must exist");
    let art = artifact(ArtifactKind::Settings, "settings");

    let resolved = resolve(&art, claude, Scope::Project);

    assert_eq!(
        resolved.disposition,
        Disposition::Native,
        "claude-code Settings is Native (a real emitted file, not a drop)",
    );
    assert_eq!(resolved.effective_kind, ArtifactKind::Settings);
}

#[test]
fn fold_remaps_effective_kind_to_the_fold_target_cell() {
    // A `Fold { into: Skill }` cell must resolve with effective_kind == Skill and `cell`
    // pointing at the *target* kind's (Skill) cell, not the folded source cell. The real
    // matrix ships no folds, so synthesize one over a cloned host (Instruction folds into
    // the host's native Skill cell).
    let claude = capability::by_id("claude-code").expect("claude-code host must exist");
    let folded = host_with_cells(
        claude,
        &[
            fold_cell(ArtifactKind::Instruction, ArtifactKind::Skill),
            native_cell(ArtifactKind::Skill),
        ],
    );
    let art = artifact(ArtifactKind::Instruction, "house-rules");

    let resolved = resolve(&art, &folded, Scope::Project);

    assert_eq!(
        resolved.effective_kind,
        ArtifactKind::Skill,
        "a fold remaps the effective kind to the fold target",
    );
    assert_eq!(
        resolved.cell.kind,
        ArtifactKind::Skill,
        "the resolved cell must be the fold *target* (Skill) cell, not the Instruction cell",
    );
    assert_eq!(
        resolved.cell.disposition,
        Disposition::Native,
        "the fold target cell is Native (a real emit), per the ≤1-hop invariant",
    );
}

#[test]
fn resolve_project_scope_unchanged() {
    for host in capability::all() {
        for kind in ArtifactKind::all() {
            let art = artifact(*kind, "demo");
            let resolved = resolve(&art, host, Scope::Project);
            assert_eq!(resolved.layout, resolved.cell.layout);
            match resolved.disposition {
                Disposition::Drop => assert_eq!(resolved.placement, Placement::Drop),
                Disposition::Native | Disposition::Fold { .. } => {
                    assert_eq!(resolved.placement, Placement::Project);
                },
            }
        }
    }
}

#[test]
fn resolve_package_scope_real_matrix() {
    let pkg = Scope::Package {
        plugin: Some("alpha"),
    };

    let claude = capability::by_id("claude-code").unwrap();
    let claude_skill = resolve(&artifact(ArtifactKind::Skill, "s"), claude, pkg);
    assert_eq!(claude_skill.placement, Placement::Package);
    assert_eq!(claude_skill.layout.path_template, "skills/{name}/SKILL.md");
    assert_eq!(claude_skill.plugin, Some("alpha"));
    assert!(claude_skill.writes_file());

    let codex = capability::by_id("codex").unwrap();
    let codex_skill = resolve(&artifact(ArtifactKind::Skill, "s"), codex, pkg);
    assert_eq!(codex_skill.placement, Placement::Package);
    assert_eq!(codex_skill.layout.path_template, "skills/{name}/SKILL.md");
    assert!(codex_skill.writes_file());

    let role = artifact(ArtifactKind::Subagent, "r");
    let codex_agent = resolve(&role, codex, pkg);
    assert!(codex_agent.is_reference_file());
    assert_eq!(codex_agent.placement, Placement::Package);
    assert_eq!(codex_agent.layout.path_template, "roles/{name}.md");
    assert_eq!(codex_agent.plugin, Some("alpha"));
    assert!(codex_agent.writes_file());

    for scope in [Scope::Project, Scope::Package { plugin: None }] {
        let native = resolve(&role, codex, scope);
        assert_eq!(native.placement, Placement::Project);
        assert_eq!(native.layout.path_template, ".codex/agents/{name}.toml");
    }

    let opencode = capability::by_id("opencode").unwrap();
    let oc_skill = resolve(&artifact(ArtifactKind::Skill, "s"), opencode, pkg);
    assert_eq!(oc_skill.placement, Placement::Inline);
    assert!(!oc_skill.writes_file());

    let agents_md = capability::by_id("agents-md").unwrap();
    let am_skill = resolve(&artifact(ArtifactKind::Skill, "s"), agents_md, pkg);
    assert_eq!(am_skill.placement, Placement::Project);
    assert_eq!(am_skill.layout.path_template, "AGENTS.md");
    assert!(am_skill.layout.merge);
    assert_eq!(am_skill.plugin, Some("alpha"));
    assert!(am_skill.writes_file());

    let root_pkg = Scope::Package { plugin: None };
    let settings = resolve(
        &artifact(ArtifactKind::Settings, "settings"),
        claude,
        root_pkg,
    );
    assert_eq!(settings.placement, Placement::Project);
    assert_eq!(settings.layout.path_template, ".claude/settings.json");
    assert_eq!(settings.plugin, None);
    assert!(settings.writes_file());

    // Native plugin cell with plugin: None downgrades to Project scope.
    let root_skill = resolve(&artifact(ArtifactKind::Skill, "s"), claude, root_pkg);
    assert_eq!(root_skill.placement, Placement::Project);
    assert_eq!(root_skill.plugin, None);
}

#[test]
fn resolve_package_fold_and_inline_synthetic() {
    let pkg = Scope::Package {
        plugin: Some("alpha"),
    };
    let claude = capability::by_id("claude-code").unwrap();

    let mut instr = *claude.kinds.get(ArtifactKind::Instruction);
    instr.plugin = PluginCell::fold(ArtifactKind::Skill);
    let mut sub = *claude.kinds.get(ArtifactKind::Subagent);
    sub.plugin = PluginCell::INLINE;
    let mut command = *claude.kinds.get(ArtifactKind::Command);
    command.plugin = PluginCell::DROP;

    let synth = host_with_cells(claude, &[instr, sub, command]);

    let folded = resolve(&artifact(ArtifactKind::Instruction, "i"), &synth, pkg);
    assert_eq!(folded.placement, Placement::Package);
    assert_eq!(folded.effective_kind, ArtifactKind::Skill);
    assert_eq!(folded.cell.kind, ArtifactKind::Skill);
    assert_eq!(
        folded.layout,
        claude.kinds.get(ArtifactKind::Skill).plugin.layout
    );
    assert_eq!(folded.plugin, Some("alpha"));
    assert!(folded.writes_file());

    let inline = resolve(&artifact(ArtifactKind::Subagent, "r"), &synth, pkg);
    assert_eq!(inline.placement, Placement::Inline);
    assert_eq!(inline.plugin, Some("alpha"));
    assert!(!inline.writes_file());

    let dropped = resolve(&artifact(ArtifactKind::Command, "c"), &synth, pkg);
    assert_eq!(dropped.placement, Placement::Drop);
    assert!(!dropped.writes_file());

    let mut pending_skill = *claude.kinds.get(ArtifactKind::Skill);
    pending_skill.plugin = PluginCell::PENDING;
    let pending_host = host_with_cells(claude, &[pending_skill]);
    let pending = resolve(&artifact(ArtifactKind::Skill, "s"), &pending_host, pkg);
    assert_eq!(pending.placement, Placement::Pending);
    assert!(!pending.writes_file());
}
