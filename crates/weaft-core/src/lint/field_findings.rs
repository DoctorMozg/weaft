//! Run the authored-field passes per artifact and decide which of their findings survive for a
//! plugin that a filter excluded.

use super::conditions::{Conditions, LintScope};
use super::hosts::{artifact_hosts, merged_contributor, per_unit, registered_host};
use super::{represented, unknown_field};
use crate::diag::{Diagnostic, FieldPath};
use crate::ir::{Artifact, Project, Unit};
use crate::pipeline::resolve::{Scope, resolve};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules::{WLC003, WLC005};

/// Keep field findings from excluded plugins only where their artifact contributes to a merge.
pub(super) fn field_findings(
    project: &Project,
    include: &dyn Fn(Option<&str>) -> bool,
    lint: LintScope<'_>,
    pass: impl Fn(Unit<'_>, &Artifact) -> Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    per_unit(project, |unit| {
        let included = include(unit.plugin_name());
        let scope = Scope::for_unit(unit);
        unit.artifacts()
            .iter()
            .flat_map(|artifact| {
                let mut findings = pass(unit, artifact);
                if !included && !findings.is_empty() {
                    let hosts: Vec<_> = artifact_hosts(unit, &artifact.frontmatter.targets)
                        .into_iter()
                        .map(|host| lint.host(host))
                        .filter(|host| lint.includes(artifact, host))
                        .filter(|host| merged_contributor(unit, &resolve(artifact, host, scope)))
                        .collect();
                    findings.retain(|d| keep_merged_field(d, artifact, &hosts));
                }
                findings
            })
            .collect()
    })
}

/// Apply the authored-field passes to a dependency role on its beneficiary's host.
pub fn reached_role_field_findings(
    unit: Unit<'_>,
    artifact: &Artifact,
    host: &HostCapabilities,
) -> Vec<Diagnostic> {
    represented::check_artifact_for_hosts(
        unit,
        artifact,
        LintScope {
            host_view: &registered_host,
            conditions: &Conditions::default(),
        },
        |candidate| candidate.id == host.id,
    )
    .into_iter()
    .chain(unknown_field::check_artifact(unit, artifact))
    .map(|finding| {
        let finding = if finding.host.is_none() {
            finding.with_host(host.id)
        } else {
            finding
        };
        finding
            .with_plugin(unit.plugin_name())
            .with_project_source(&artifact.source_path, &unit.project.root)
    })
    .collect()
}

fn keep_merged_field(
    finding: &Diagnostic,
    artifact: &Artifact,
    hosts: &[&HostCapabilities],
) -> bool {
    if hosts.is_empty() || ![&WLC003, &WLC005].contains(&finding.rule()) {
        return false;
    }
    // A host in an override path is part of the source. Only top-level advice is host-scoped.
    let top_level = finding.advisory_identity().and_then(|identity| {
        artifact.frontmatter.fields.keys().find(|key| {
            let top_level = finding.clone().with_leaf(FieldPath::top_level(key));
            top_level.advisory_identity().as_ref() == Some(&identity)
        })
    });
    top_level.is_none_or(|key| {
        hosts
            .iter()
            .any(|host| finding.field_covers(Some(host.id), key))
    })
}

#[cfg(test)]
#[path = "field_findings_tests.rs"]
mod tests;
