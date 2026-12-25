//! Findings about authored file names, which compile reports before any render can hide them.

use super::findings::companion_discovery_error;
use super::input::{CompileInput, unit_supports_host};
use weaft_core::companions;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Project;
use weaft_core::pipeline::resolve::{Scope, resolve};
use weaft_hosts::capability::HostCapabilities;
use weaft_targets::Target;

pub(crate) fn root_name_findings(input: &CompileInput<'_>, target: &dyn Target) -> Vec<Diagnostic> {
    let local = input
        .project
        .units()
        .into_iter()
        .filter_map(|unit| {
            let plugin = unit
                .plugin
                .filter(|p| input.filter.includes(Some(&p.name)))?;
            Some(
                plugin
                    .root_files
                    .files
                    .diagnostics(unit, &plugin.dir, Some(target.id())),
            )
        })
        .flatten();
    local
        .chain(shared_name_findings(input.project, Some(target.id())))
        .collect()
}

pub(crate) fn shared_name_findings(
    project: &Project,
    host: Option<&'static str>,
) -> impl Iterator<Item = Diagnostic> {
    project
        .collection
        .iter()
        .flat_map(|collection| &collection.shared_resources)
        .flat_map(move |resource| resource.diagnostics(&project.root, host))
}

/// Parameter failure can stop compilation before any later unit is reached.
/// Only selected skills and contributors to this host's merged output are in scope.
pub(super) fn failed_host_companion_names(
    input: &CompileInput<'_>,
    host: &HostCapabilities,
) -> Vec<Diagnostic> {
    let mut names = Vec::new();
    for unit in input.project.units() {
        let included = input.filter.includes(unit.plugin_name());
        for skill in unit.skills() {
            let resolved = resolve(skill, host, Scope::for_unit(unit));
            let merged = unit_supports_host(unit, host.id)
                && skill.frontmatter.targets.supports(host.id)
                && resolved.writes_file()
                && resolved.layout.merge;
            if !included && !merged {
                continue;
            }
            let Some(root) = companions::directory_root(unit, skill) else {
                continue;
            };
            match input.sources().companions(skill, unit, false) {
                Ok(discovered) => {
                    names.extend(discovered.variants.diagnostics(unit, root, Some(host.id)));
                },
                Err(error) => {
                    if included {
                        names.push(companion_discovery_error(
                            &error,
                            skill,
                            &input.project.root,
                            &resolved,
                        ));
                    }
                },
            }
        }
    }
    names
}
