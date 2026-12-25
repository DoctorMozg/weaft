//! One capability cell per `(host, kind)` pair, and the helpers hosts build their tables from.

use serde::Serialize;

use super::{
    Disposition, FieldMap, FieldRule, FrontmatterDialect, Layout, OmittedField, PluginCell,
};
use crate::budget::{Budget, BudgetSeverity, BudgetUnit};
use crate::kind::ArtifactKind;
use crate::serfmt::SerFormat;
use crate::tokens::Tokenizer;

/// The full capability cell for one `(host, kind)` pair.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct KindCapabilities {
    pub kind: ArtifactKind,
    pub disposition: Disposition,
    pub layout: Layout,
    pub format: SerFormat,
    pub frontmatter_dialect: Option<FrontmatterDialect>,
    pub field_map: FieldMap,
    pub budget: Option<Budget>,
    /// Fields this cell drops by design (ADR-0014 §1 cond. 4); hidden from templates.
    #[serde(skip)]
    pub omitted_on_purpose: &'static [OmittedField],
    /// Plugin-scope disposition, layout and namespace rules (ADR-0013 item 2).
    #[serde(skip)]
    pub plugin: PluginCell,
}

/// A host's cells for all nine kinds, keyed by [`ArtifactKind::index`]. A fixed array keeps it
/// const-constructible and deterministic, and a host cannot compile with a missing cell.
#[derive(Debug, Clone, Copy)]
pub struct KindCapabilitiesTable(pub [KindCapabilities; 9]);

impl KindCapabilitiesTable {
    /// The cell for `kind`; `index()` is a bijection onto `0..9`, so this never panics.
    #[must_use]
    pub fn get(&self, kind: ArtifactKind) -> &KindCapabilities {
        &self.0[kind.index()]
    }
}

/// Soft token budget shared by skill cells; a weaft heuristic, not a host limit.
pub(super) const fn skill_token_budget(limit: usize) -> Budget {
    Budget {
        limit,
        unit: BudgetUnit::Tokens(Tokenizer::Cl100kBase),
        severity: BudgetSeverity::Soft,
        source: "weaft heuristic",
    }
}

/// A `Drop` cell; its layout and format are placeholders that are never read.
pub(super) const fn drop_cell(kind: ArtifactKind) -> KindCapabilities {
    KindCapabilities {
        kind,
        disposition: Disposition::Drop,
        layout: Layout {
            path_template: "",
            merge: false,
        },
        format: SerFormat::PlainMarkdown,
        frontmatter_dialect: None,
        field_map: FieldMap(&[]),
        budget: None,
        omitted_on_purpose: &[],
        plugin: PluginCell::DROP,
    }
}

/// A `Native` plain-Markdown cell merged into one shared file, e.g. `AGENTS.md`.
pub(super) const fn merged_markdown_cell(
    kind: ArtifactKind,
    path_template: &'static str,
    budget: Option<Budget>,
) -> KindCapabilities {
    KindCapabilities {
        kind,
        disposition: Disposition::Native,
        layout: Layout {
            path_template,
            merge: true,
        },
        format: SerFormat::PlainMarkdown,
        frontmatter_dialect: None,
        field_map: FieldMap(&[]),
        budget,
        omitted_on_purpose: &[],
        plugin: PluginCell::PROJECT,
    }
}

pub(super) const fn json_singleton_cell(
    kind: ArtifactKind,
    path_template: &'static str,
    merge: bool,
    plugin: PluginCell,
) -> KindCapabilities {
    KindCapabilities {
        kind,
        disposition: Disposition::Native,
        layout: Layout {
            path_template,
            merge,
        },
        format: SerFormat::Json,
        frontmatter_dialect: None,
        field_map: FieldMap(&[]),
        budget: None,
        omitted_on_purpose: &[],
        plugin,
    }
}

/// A hook cell shipped only in a plugin package as `hooks/hooks.json` (ADR-0027 D6).
pub(super) const fn package_hook_cell() -> KindCapabilities {
    KindCapabilities {
        format: SerFormat::Json,
        plugin: PluginCell::native("hooks/hooks.json", true),
        ..drop_cell(ArtifactKind::Hook)
    }
}

pub(super) const fn project_yaml(
    kind: ArtifactKind,
    path_template: &'static str,
    fields: &'static [FieldRule],
) -> KindCapabilities {
    KindCapabilities {
        kind,
        disposition: Disposition::Native,
        layout: Layout {
            path_template,
            merge: false,
        },
        format: SerFormat::YamlFrontmatterMarkdown,
        frontmatter_dialect: Some(FrontmatterDialect::YamlDashes),
        field_map: FieldMap(fields),
        ..drop_cell(kind)
    }
}

#[cfg(test)]
#[path = "cells_tests.rs"]
mod tests;
