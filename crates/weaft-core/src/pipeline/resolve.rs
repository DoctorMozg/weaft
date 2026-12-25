//! The `resolve` stage — disposition (native / fold / drop) + effective-kind remap.
//!
//! `resolve` is the first new stage of the seven-stage pipeline (parse → **resolve** → render →
//! map → serialize → emit → merge). For one `(artifact, host)` pair it reads the host's
//! kind-scoped capability cell and decides what the host does with that kind:
//!
//! - [`Disposition::Native`] / [`Disposition::Drop`] — the effective kind is the artifact's own
//!   kind and the resolved cell is that kind's cell.
//! - [`Disposition::Fold`] — the kind folds into another kind's output, so the effective kind
//!   becomes the fold target and the resolved cell is the *target* kind's cell.
//!
//! It is a pure function of `(artifact.kind, host)` plus the capability matrix — no templates,
//! no I/O (C-PIPELINE). The downstream [`crate::pipeline::map`] stage reads the host id and the
//! resolved cell off the returned [`Resolved`], so both are carried through.
//!
//! Primary entry point: [`resolve`] is infallible and assumes a well-formed matrix; the ≤1-hop
//! fold invariant (C-SUPPORT-DISPOSITION) is enforced statically by the capability matrix tests.

use crate::ir::{Artifact, Unit};
use weaft_hosts::capability::{
    Disposition, HostCapabilities, KindCapabilities, Layout, PluginDisposition,
};
use weaft_hosts::kind::ArtifactKind;

/// Resolution scope: flat project layout or a collection's package-mode scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope<'a> {
    /// Flat project layout (no `plugins_dir:`).
    Project,
    /// Collection package mode; `plugin: None` for project-level artifacts from `weaft.yaml`.
    Package { plugin: Option<&'a str> },
}

impl<'a> Scope<'a> {
    /// Choose the resolution scope for `unit`: package mode for collections, project scope for
    /// flat projects.
    #[must_use]
    pub fn for_unit(unit: Unit<'a>) -> Self {
        if unit.project.is_collection() {
            Self::Package {
                plugin: unit.plugin_name(),
            }
        } else {
            Self::Project
        }
    }
}

/// Where an artifact lands on a host after resolving its kind and scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Emitted at the host's project-scope layout.
    Project,
    /// Emitted inside a plugin package.
    Package,
    /// Consumed by a code-plugin generator rather than written as a standalone file.
    Inline,
    /// Dropped because the host cannot represent the kind.
    Drop,
    /// Dropped while the host's plugin API is pending release.
    Pending,
}

/// The outcome of resolving one `(artifact, host)` pair, consumed by the render/map/emit
/// stages.
///
/// The `'a` lifetime ties the borrowed [`KindCapabilities`] `cell` to the host it was resolved
/// against. Shipped host consts are `'static`, but the resolver also accepts a temporary host
/// (so fold logic can be exercised against a synthetic matrix), so the cell borrow is generic
/// rather than `'static`.
#[derive(Debug, Clone, Copy)]
pub struct Resolved<'a> {
    /// The kind whose output this artifact contributes to. Equals the artifact's own kind for
    /// `Native`/`Drop`; for a fold it is the fold target kind.
    pub effective_kind: ArtifactKind,
    /// What the host does with this artifact's kind.
    pub disposition: Disposition,
    /// The capability cell that governs emission. For a fold this is the *target* kind's cell
    /// (the one that actually emits), not the folded source cell.
    pub cell: &'a KindCapabilities,
    /// The id of the host this was resolved against (e.g. `"claude-code"`). The `map` stage
    /// needs it to read `FieldSource::TargetOverride` blocks via `Targets::override_for`.
    pub host_id: &'static str,
    /// Resolved emission placement for this artifact on this host and scope.
    pub placement: Placement,
    /// Layout governing the emitted path and merge behavior.
    pub layout: Layout,
    /// Owning plugin in a collection (`None` for flat projects and project-level artifacts).
    pub plugin: Option<&'a str>,
}

impl Resolved<'_> {
    /// Whether this resolved artifact produces a file on disk (`Project` or `Package` placement).
    #[must_use]
    pub fn writes_file(&self) -> bool {
        matches!(self.placement, Placement::Project | Placement::Package)
    }

    /// Whether the host's output holds this artifact's rendered body, in a file or in plugin code.
    #[must_use]
    pub fn renders(&self) -> bool {
        self.writes_file() || self.placement == Placement::Inline
    }

    /// Whether a directory skill's other files ship beside it on `host`.
    #[must_use]
    pub fn ships_companions(&self, host: &HostCapabilities) -> bool {
        host.supports_assets && self.writes_file() && self.layout.has_skill_directory()
    }

    /// The package file has a rendered body and no native frontmatter.
    #[must_use]
    pub fn is_reference_file(&self) -> bool {
        self.placement == Placement::Package
            && self.cell.plugin.disposition == PluginDisposition::ReferenceFile
    }
}

/// Resolve one `(artifact, host, scope)` triple into a [`Resolved`], assuming a well-formed matrix.
///
/// For `Scope::Project`, `Native`/`Drop` keep the artifact's own kind and cell, and `Fold { into }`
/// remaps to `into`'s cell. For `Scope::Package`, resolution follows the plugin-scope cell
/// (ADR-0013 items 2–3), downgrading `Native`/`Fold`/`Inline` to `Project` when `plugin` is `None`.
#[must_use]
pub fn resolve<'a>(
    artifact: &Artifact,
    host: &'a HostCapabilities,
    scope: Scope<'a>,
) -> Resolved<'a> {
    match scope {
        Scope::Project => resolve_project(artifact, host, None),
        Scope::Package { plugin } => resolve_package(artifact, host, plugin),
    }
}

fn resolve_project<'a>(
    artifact: &Artifact,
    host: &'a HostCapabilities,
    plugin: Option<&'a str>,
) -> Resolved<'a> {
    let cell = host.kinds.get(artifact.kind);
    match cell.disposition {
        Disposition::Native => Resolved {
            effective_kind: artifact.kind,
            disposition: cell.disposition,
            cell,
            host_id: host.id,
            placement: Placement::Project,
            layout: cell.layout,
            plugin,
        },
        Disposition::Drop => Resolved {
            effective_kind: artifact.kind,
            disposition: cell.disposition,
            cell,
            host_id: host.id,
            placement: Placement::Drop,
            layout: cell.layout,
            plugin,
        },
        Disposition::Fold { into } => {
            let target = host.kinds.get(into);
            Resolved {
                effective_kind: into,
                disposition: cell.disposition,
                cell: target,
                host_id: host.id,
                placement: Placement::Project,
                layout: target.layout,
                plugin,
            }
        },
    }
}

fn resolve_package<'a>(
    artifact: &Artifact,
    host: &'a HostCapabilities,
    plugin: Option<&'a str>,
) -> Resolved<'a> {
    let cell = host.kinds.get(artifact.kind);
    let pcell = cell.plugin;
    match pcell.disposition {
        PluginDisposition::Native
        | PluginDisposition::Fold { .. }
        | PluginDisposition::ReferenceFile
        | PluginDisposition::Inline
            if plugin.is_none() =>
        {
            resolve_project(artifact, host, None)
        },
        // A package-only kind (Hook) has a Drop project cell, so the plugin cell decides here.
        PluginDisposition::Native | PluginDisposition::ReferenceFile => Resolved {
            effective_kind: artifact.kind,
            disposition: Disposition::Native,
            cell,
            host_id: host.id,
            placement: Placement::Package,
            layout: pcell.layout,
            plugin,
        },
        PluginDisposition::Fold { into } => {
            let target = host.kinds.get(into);
            Resolved {
                effective_kind: into,
                disposition: Disposition::Fold { into },
                cell: target,
                host_id: host.id,
                placement: Placement::Package,
                layout: target.plugin.layout,
                plugin,
            }
        },
        PluginDisposition::Inline => Resolved {
            effective_kind: artifact.kind,
            disposition: cell.disposition,
            cell,
            host_id: host.id,
            placement: Placement::Inline,
            layout: pcell.layout,
            plugin,
        },
        PluginDisposition::Project => resolve_project(artifact, host, plugin),
        PluginDisposition::Drop => Resolved {
            effective_kind: artifact.kind,
            disposition: cell.disposition,
            cell,
            host_id: host.id,
            placement: if pcell.pending {
                Placement::Pending
            } else {
                Placement::Drop
            },
            layout: pcell.layout,
            plugin,
        },
    }
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "resolve_hook_resolve_tests.rs"]
mod hook_resolve_tests;
