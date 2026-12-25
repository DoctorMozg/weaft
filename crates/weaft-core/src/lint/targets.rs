//! Target-validity lints: unknown target ids (hard errors) and the disposition-driven drop
//! warning.
//!
//! The drop rule is a single generic pass over [`weaft_hosts::capability::Disposition`]: for
//! every artifact genuinely *present* in `project.artifacts`, each host the artifact targets is
//! resolved; a host whose capability cell resolves [`weaft_hosts::capability::Disposition::Drop`] yields one warning naming
//! both the artifact and the host (C-SUPPORT-DISPOSITION). This replaces the two bespoke v1
//! warnings that hardcoded `supports_assets` / `supports_subagents` bools.
//!
//! Scope is **present artifacts only**: an undeclared config kind synthesizes no artifact
//! (only declared singletons are materialized), so it never floods the lint. The hard-byte budget
//! check is *not* here — it needs the merged bytes, so it lives in `weaft-cli/merge_and_check`.

use super::conditions::{Conditions, LintScope};
use super::hosts::{artifact_hosts, per_unit, registered_host};
use super::target_ids::check_ids;
use crate::diag::Diagnostic;
use crate::fs;
use crate::ir::{Artifact, Project, Unit};
use crate::pipeline::emit::output_path;
use crate::pipeline::resolve::{Placement, Scope, resolve};
use crate::plugin::diags;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

pub fn check(project: &Project) -> Vec<Diagnostic> {
    let conditions = Conditions::evaluate(project, &registered_host, &|_| true);
    let lint = LintScope {
        host_view: &registered_host,
        conditions: &conditions,
    };
    let mut out = check_with_scope(project, lint);
    out.extend(conditions.errors);
    out
}

pub(super) fn check_with_scope(project: &Project, lint: LintScope<'_>) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    // Unknown target ids — hard errors — across the project and every artifact.
    check_ids(&project.info.targets, None, &mut out);
    out.extend(per_unit(project, |unit| check_unit(unit, lint)));
    out
}

/// Artifact ids, drops and empty intersections for one unit, against its effective hosts.
fn check_unit(unit: Unit<'_>, lint: LintScope<'_>) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for artifact in unit.artifacts() {
        check_ids(&artifact.frontmatter.targets, Some(artifact), &mut out);
    }

    // Placement-driven warnings (drops, opencode pending, outside-package, inline-assets),
    // scoped to present artifacts.
    for artifact in unit.artifacts() {
        for host in artifact_hosts(unit, &artifact.frontmatter.targets) {
            let host = lint.host(host);
            if lint.includes(artifact, host) {
                out.extend(placement_warnings(unit, artifact, host));
            }
        }
    }

    // Empty-intersection warning: an artifact with a non-empty `supported` list that shares
    // no host with the project's effective set will never be compiled. This is always a
    // configuration mistake, not an intentional no-op.
    for artifact in unit.artifacts() {
        let explicit = &artifact.frontmatter.targets.supported;
        if !explicit.is_empty() && artifact_hosts(unit, &artifact.frontmatter.targets).is_empty() {
            out.push(
                Diagnostic::warning(
                    &rules::WLC002,
                    format!(
                        "{} `{}` targets {:?} but none overlap the project's effective host set; \
                         it will never be compiled",
                        artifact.kind.serde_name(),
                        artifact.frontmatter.name,
                        explicit,
                    ),
                )
                .with_artifact(artifact.kind, &artifact.frontmatter.name),
            );
        }
    }

    out
}

/// Placement warnings for one `(unit, artifact, host)` triple: drops, pending opencode cells,
/// project-scope files written outside a host's packages, and inlined skills with `assets/`.
fn placement_warnings(
    unit: Unit<'_>,
    artifact: &Artifact,
    host: &HostCapabilities,
) -> Vec<Diagnostic> {
    let resolved = resolve(artifact, host, Scope::for_unit(unit));
    match resolved.placement {
        Placement::Drop => vec![drop_warning(artifact, host.id).with_plugin(unit.plugin_name())],
        Placement::Pending => vec![diags::opencode_pending(artifact, unit.plugin_name())],
        Placement::Project if unit.project.is_collection() && host.package.is_some() => {
            let path = output_path(&resolved, &artifact.frontmatter.name);
            vec![diags::outside_package(
                artifact,
                host.id,
                &path,
                unit.plugin_name(),
            )]
        },
        Placement::Inline if artifact.kind == ArtifactKind::Skill => {
            let Some(plugin) = unit.plugin_name() else {
                return Vec::new();
            };
            let has_assets = fs::list_assets(unit.source_dir()).is_ok_and(|a| !a.is_empty());
            if has_assets {
                vec![diags::inline_assets(artifact, host.id, plugin)]
            } else {
                Vec::new()
            }
        },
        Placement::Project | Placement::Package | Placement::Inline => Vec::new(),
    }
}

/// Share the placement rule with build so both commands identify drops the same way.
fn drop_warning(artifact: &Artifact, host_id: &str) -> Diagnostic {
    Diagnostic::warning(
        &rules::WLC001,
        format!(
            "{} `{}` targets `{host_id}`, which cannot represent its kind; it will be skipped",
            artifact.kind.serde_name(),
            artifact.frontmatter.name,
        ),
    )
    .with_artifact(artifact.kind, &artifact.frontmatter.name)
}

#[cfg(test)]
#[path = "targets_tests.rs"]
mod tests;
