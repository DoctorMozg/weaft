//! Count package roles once per authored source after the host and package gates.

use super::rows::{TokenRowReport, artifact_label, print_line};
use crate::compile::findings::same_role_finding;
use crate::compile::finish::finish_target_with_collisions;
use crate::compile::input::CompileInput;
use crate::compile::merge::Member;
use crate::compile::output::TokenInventory;
use crate::console::errln;
use crate::diagnostics::report;
use crate::paths::filesystem_member_path;
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Project;
use weaft_core::pipeline::resolve::{Scope, resolve};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;
use weaft_targets::Target;

/// Count authored sources after applying the gates owned by their beneficiary or host.
pub(super) fn print_reference_roles(
    input: &CompileInput<'_>,
    target: &dyn Target,
    inventory: TokenInventory,
    rows: TokenRowReport,
) -> bool {
    let (members, mut findings) =
        finish_target_with_collisions(inventory.output, input.filter, Vec::new());
    findings.retain(|d| {
        // The ordinary pass already printed any matching raw include rejection.
        if d.rule() == &rules::WLP019
            && rows
                .reported_raw_includes
                .iter()
                .any(|known| known.plugin == d.plugin && same_role_finding(known, d))
        {
            return false;
        }
        [
            &rules::WLT001,
            &rules::WLP002,
            &rules::WLP005,
            &rules::WLP006,
            &rules::WLP007,
            &rules::WLP015,
            &rules::WLP019,
            &rules::WLH006,
        ]
        .contains(&d.rule())
            || ([&rules::WLC016, &rules::WLC017].contains(&d.rule()) && is_package_role_finding(d))
    });
    merge_row_findings(&mut findings, rows.findings);
    let rejected = report(&findings).has_errors() || !inventory.errors.is_empty();
    for error in inventory.errors {
        errln!("{error:?}");
    }
    if !inventory.gates.host_blocked {
        let blocked_packages = inventory
            .gates
            .packages
            .iter()
            .map(|name| weaft_core::ir::package_root(name))
            .collect::<Vec<_>>();
        print_finalized_roles(
            input.project,
            target.capabilities(),
            &members,
            &blocked_packages,
        );
    }
    rejected
}

fn print_finalized_roles(
    project: &Project,
    host: &HostCapabilities,
    members: &BTreeMap<PathBuf, Member>,
    blocked_packages: &[PathBuf],
) {
    let mut bodies = BTreeMap::new();
    for (path, member) in members {
        if blocked_packages
            .iter()
            .any(|package| path.starts_with(package))
        {
            continue;
        }
        for source in &member.sources {
            if source.kind == ArtifactKind::Subagent.serde_name() {
                bodies
                    .entry(source.source_path.as_str())
                    .or_insert(&member.contents);
            }
        }
    }
    for unit in project.units() {
        let Some(owner) = unit.plugin_name() else {
            continue;
        };
        for artifact in unit.agents() {
            let resolved = resolve(artifact, host, Scope::for_unit(unit));
            let path = artifact
                .source_path
                .strip_prefix(&project.root)
                .expect("authored role belongs to the project");
            if let Some(body) = bodies.get(filesystem_member_path(path).as_str()) {
                let body = std::str::from_utf8(body).expect("emitted roles are UTF-8");
                let label = format!("[{owner}] {}", artifact_label(artifact));
                print_line(&label, body, resolved.cell.budget, host);
            }
        }
    }
}

fn merge_row_findings(findings: &mut Vec<Diagnostic>, row_findings: Vec<Diagnostic>) {
    for finding in row_findings {
        if !findings.iter().any(|known| {
            known.plugin == finding.plugin
                && known.artifact == finding.artifact
                && known.severity == finding.severity
                && same_role_finding(known, &finding)
        }) {
            findings.push(finding);
        }
    }
}

fn is_package_role_finding(finding: &Diagnostic) -> bool {
    finding.plugin.is_some()
        && finding
            .artifact
            .as_ref()
            .is_some_and(|a| a.kind == ArtifactKind::Subagent)
}
