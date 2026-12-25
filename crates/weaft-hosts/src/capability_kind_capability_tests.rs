//! Kind-scoped capability sub-structs, the declarative field-map, and the `FieldSource`
//! distinction.

use super::*;
use crate::kind::ArtifactKind;
use crate::serfmt::SerFormat;

/// Build a representative cell for one kind. Every cell carries the same layout/format
/// shape so the table-totality test only varies `kind`.
fn cell_for(kind: ArtifactKind) -> KindCapabilities {
    KindCapabilities {
        kind,
        disposition: Disposition::Native,
        layout: Layout {
            path_template: "skills/{name}/SKILL.md",
            merge: false,
        },
        format: SerFormat::YamlFrontmatterMarkdown,
        frontmatter_dialect: Some(FrontmatterDialect::YamlDashes),
        field_map: FieldMap(&[]),
        budget: None,
        omitted_on_purpose: &[],
        plugin: PluginCell::DROP,
    }
}

/// Assemble a full table, placing each kind's cell at its own `index()` slot so the
/// array key (index) matches the cell's kind — exactly the invariant `get` relies on.
fn full_table() -> KindCapabilitiesTable {
    // `KindCapabilities` is not `Default`, so seed every slot then overwrite by index.
    let mut cells: [KindCapabilities; 9] = [
        cell_for(ArtifactKind::Instruction),
        cell_for(ArtifactKind::Skill),
        cell_for(ArtifactKind::Subagent),
        cell_for(ArtifactKind::Command),
        cell_for(ArtifactKind::McpServer),
        cell_for(ArtifactKind::Settings),
        cell_for(ArtifactKind::Plugin),
        cell_for(ArtifactKind::Hook),
        cell_for(ArtifactKind::Ignore),
    ];
    for kind in ArtifactKind::all() {
        cells[kind.index()] = cell_for(*kind);
    }
    KindCapabilitiesTable(cells)
}

#[test]
fn field_source_roundtrips_its_inner_key() {
    // The `key()` accessor exposes the inner field name regardless of source variant.
    let over = FieldSource::TargetOverride("always_apply");
    let top = FieldSource::TopLevel("tools");
    assert_eq!(over.key(), "always_apply");
    assert_eq!(top.key(), "tools");
}

#[test]
fn field_source_top_level_flag_key_is_its_key() {
    // Lint and map look rules up by `key()`, so the flag source must answer with the
    // boolean field it reads, whichever fixed value it emits.
    let list = FieldSource::TopLevelFlag {
        key: "readonly",
        emit: FlagEmit::List(&["Write"]),
    };
    let flag = FieldSource::TopLevelFlag {
        key: "is_background",
        emit: FlagEmit::Bool(true),
    };
    assert_eq!(list.key(), "readonly");
    assert_eq!(flag.key(), "is_background");
}

#[test]
fn table_get_is_total_over_every_kind_on_every_host() {
    // Each registered cell must sit at its own kind's `index()` slot, or `get` hands back
    // another kind's capabilities.
    for host in all().iter().copied().chain([&PI_SUBAGENTS]) {
        for kind in ArtifactKind::all() {
            assert_eq!(host.kinds.get(*kind).kind, *kind, "{}", host.id);
        }
    }
}

/// `(kind, into)` pairs whose fold target is not `Native`, i.e. a fold chain or a drop.
fn broken_folds(table: &KindCapabilitiesTable) -> Vec<(ArtifactKind, ArtifactKind)> {
    ArtifactKind::all()
        .iter()
        .filter_map(|kind| match table.get(*kind).disposition {
            Disposition::Fold { into } if table.get(into).disposition != Disposition::Native => {
                Some((*kind, into))
            },
            _ => None,
        })
        .collect()
}

fn table_with_folds(folds: &[(ArtifactKind, ArtifactKind)]) -> KindCapabilitiesTable {
    let mut table = full_table();
    for (kind, into) in folds {
        table.0[kind.index()].disposition = Disposition::Fold { into: *into };
    }
    table
}

#[test]
fn every_registered_fold_terminates_native_within_one_hop() {
    // C-SUPPORT-DISPOSITION: no registered host folds into a kind that itself folds or drops.
    for host in all().iter().copied().chain([&PI_SUBAGENTS]) {
        assert_eq!(broken_folds(&host.kinds), [], "{}", host.id);
    }
}

#[test]
fn fold_check_accepts_a_single_hop_and_flags_chains_and_drops() {
    // Guards the check above against passing vacuously: today's matrix has no fold cells.
    let single_hop = table_with_folds(&[(ArtifactKind::Instruction, ArtifactKind::Skill)]);
    assert_eq!(broken_folds(&single_hop), []);

    let chain = table_with_folds(&[
        (ArtifactKind::Instruction, ArtifactKind::Skill),
        (ArtifactKind::Skill, ArtifactKind::Subagent),
    ]);
    assert_eq!(
        broken_folds(&chain),
        [(ArtifactKind::Instruction, ArtifactKind::Skill)],
    );

    let mut into_drop = table_with_folds(&[(ArtifactKind::Instruction, ArtifactKind::Skill)]);
    into_drop.0[ArtifactKind::Skill.index()].disposition = Disposition::Drop;
    assert_eq!(
        broken_folds(&into_drop),
        [(ArtifactKind::Instruction, ArtifactKind::Skill)],
    );
}
