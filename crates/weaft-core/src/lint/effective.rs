//! Select each artifact's override block for every host that compiles it, and report what the
//! selection and the value mapping reject, without rendering.

use super::conditions::LintScope;
use super::hosts::{artifact_hosts, merged_contributor};
use crate::diag::Diagnostic;
use crate::ir::Project;
use crate::params;
use crate::pipeline::map::mapped_value_findings;
use crate::pipeline::overrides;
use crate::pipeline::resolve::{Placement, Scope, resolve};

/// Select each included artifact's override block for every host that compiles it, with the
/// unit's parameters. Excluded merge contributors retain only WLC016.
pub(super) fn effective_overrides(
    project: &Project,
    include: &dyn Fn(Option<&str>) -> bool,
    lint: LintScope<'_>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for unit in project.units() {
        let plugin = unit.plugin_name();
        let included = include(plugin);
        let declared = &unit.info().parameters;
        // A failed override is reported as a parameter error; selection skips what reads it.
        let params = params::resolve_for_selection(declared, lint.conditions.overrides);
        let scope = Scope::for_unit(unit);
        for artifact in unit.artifacts() {
            for host in artifact_hosts(unit, &artifact.frontmatter.targets)
                .into_iter()
                .map(|host| lint.host(host))
                .filter(|host| lint.includes(artifact, host))
            {
                let resolved = resolve(artifact, host, scope);
                if !included && !merged_contributor(unit, &resolved) {
                    continue;
                }
                if !matches!(
                    resolved.placement,
                    Placement::Project | Placement::Package | Placement::Inline
                ) {
                    continue;
                }
                let (view, errors) = overrides::select_resolved_for_diagnostics(
                    artifact,
                    &resolved,
                    declared,
                    &params.values,
                    &params.unresolved,
                );
                out.extend(errors.into_iter().map(|d| {
                    d.with_plugin(plugin)
                        .with_project_source(&artifact.source_path, &project.root)
                }));
                if let Some(view) = view.filter(|_| included) {
                    out.extend(mapped_value_findings(
                        &resolved,
                        artifact,
                        &view,
                        &project.root,
                    ));
                }
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "effective_tests.rs"]
mod tests;
