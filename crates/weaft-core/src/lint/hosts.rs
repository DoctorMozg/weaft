//! The hosts and units a lint pass visits. This is the lowest lint layer and imports no sibling.

use crate::diag::Diagnostic;
use crate::ir::{Project, Targets, Unit};
use crate::pipeline::resolve::Resolved;
use weaft_hosts::capability::HostCapabilities;

/// The compiler's selected view of a declared host (after declaration and flavor selection).
pub type HostView<'a> = &'a dyn Fn(&'static HostCapabilities) -> &'static HostCapabilities;

pub(super) fn registered_host(host: &'static HostCapabilities) -> &'static HostCapabilities {
    host
}

/// The hosts a project targets: its declared `supported` list, or every implicit target if
/// the list is empty. Unknown ids are skipped here (reported by [`super::targets::check`]).
pub fn project_hosts(project: &Project) -> Vec<&'static HostCapabilities> {
    crate::ir::info_hosts(&project.info)
}

/// Effective hosts for one artifact: the unit's hosts intersected with the artifact's own
/// `targets.supported`.
pub fn artifact_hosts(
    unit: Unit<'_>,
    artifact_targets: &Targets,
) -> Vec<&'static HostCapabilities> {
    crate::ir::unit_hosts(unit)
        .into_iter()
        .filter(|h| artifact_targets.supports(h.id))
        .collect()
}

/// Run a unit-scoped pass over every unit, tagging each finding with the unit's plugin.
pub(super) fn per_unit(
    project: &Project,
    pass: impl Fn(Unit<'_>) -> Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    project
        .units()
        .into_iter()
        .flat_map(|unit| {
            pass(unit)
                .into_iter()
                .map(move |d| d.with_plugin(unit.plugin_name()))
        })
        .collect()
}

/// The caller has already intersected unit and artifact hosts.
pub(super) fn merged_contributor(unit: Unit<'_>, resolved: &Resolved<'_>) -> bool {
    unit.plugin.is_some()
        && unit.project.info.targets.supports(resolved.host_id)
        && resolved.writes_file()
        && resolved.layout.merge
}
