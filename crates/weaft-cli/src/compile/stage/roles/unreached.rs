//! Roles no plugin reached: package paths reserved for them and the warnings they earn.

use super::collect::role_source;
use crate::compile::input::{CompileInput, unit_supports_host};
use crate::compile::locations::source_entry;
use crate::compile::output::Unrendered;
use crate::compile::state::Emissions;
use crate::paths::{filesystem_member_path, normalize_separators};
use std::collections::BTreeSet;
use std::path::PathBuf;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Unit;
use weaft_core::params::ParamValues;
use weaft_core::pipeline::emit::output_path;
use weaft_core::pipeline::resolve::{Scope, resolve};
use weaft_core::render::RoleLookup;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

pub(in crate::compile) fn reserve_roles(
    emissions: &mut Emissions,
    unit: Unit<'_>,
    host: &'static HostCapabilities,
) -> miette::Result<()> {
    if !host.has_reference_roles() {
        return Ok(());
    }
    let params = ParamValues::new();
    let lookup = RoleLookup::new(unit, host, &params, &[]);
    let mut reserved = BTreeSet::new();
    for role in lookup.claims() {
        let (_, artifact) = role_source(unit.project, role);
        let resolved = resolve(artifact, host, Scope::for_unit(unit));
        let path = output_path(&resolved, role.name);
        // Several unreached sources can supply the same package reference file.
        if !reserved.insert(PathBuf::from(normalize_separators(&path))) {
            continue;
        }
        emissions.push_unrendered(Unrendered {
            plugin: unit.plugin_name().map(str::to_owned),
            path,
            source: Some(source_entry(artifact, &unit.project.root)?),
        });
    }
    Ok(())
}

pub(in crate::compile) fn unrepresented_role_findings(
    emissions: &Emissions,
    input: &CompileInput<'_>,
    host: &HostCapabilities,
) -> Vec<Diagnostic> {
    let mut findings = Vec::new();
    if !host.has_reference_roles() {
        return findings;
    }
    for unit in input.project.units() {
        if !input.filter.includes(unit.plugin_name()) || !unit_supports_host(unit, host.id) {
            continue;
        }
        if unit
            .plugin_name()
            .is_some_and(|name| emissions.has_package_files(name))
        {
            continue;
        }
        for role in unit.agents().filter(|role| {
            resolve(role, host, Scope::for_unit(unit)).is_reference_file()
                && role.frontmatter.targets.supports(host.id)
                && !emissions.role_emitted(&role.source_path)
        }) {
            let path = role
                .source_path
                .strip_prefix(&unit.project.root)
                .expect("authored role is in the project");
            let name = &role.frontmatter.name;
            findings.push(
                Diagnostic::warning(
                    &rules::WLC001,
                    format!(
                        "subagent `{name}` from `{}` has no eligible beneficiary on `{}`",
                        filesystem_member_path(path),
                        host.id
                    ),
                )
                .with_host(host.id)
                .with_artifact(ArtifactKind::Subagent, name)
                .with_plugin(unit.plugin_name()),
            );
        }
    }
    findings
}
