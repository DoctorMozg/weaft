//! Which artifacts a unit counts on a host, decided before any render.

use crate::compile::findings::restriction_finding;
use crate::compile::preselect::admit_overrides;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::ir::{Artifact, Unit};
use weaft_core::params::{self, ParamValues, SelectionParams};
use weaft_core::pipeline::resolve::{Resolved, Scope, resolve};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;
use weaft_targets::Target;

/// One unit's resolved parameters and the artifacts it admitted on a host.
pub(super) type UnitRows<'a> = (Unit<'a>, ParamValues, Vec<(&'a Artifact, Resolved<'a>)>);

/// Admit `unit`'s countable artifacts on `target` before any render, so a later template error
/// cannot hide an independent guard finding or advisory.
pub(super) fn admit_unit<'a>(
    unit: Unit<'a>,
    selection: &mut Option<SelectionParams>,
    target: &dyn Target,
    overrides: &[(String, String)],
    findings: &mut Vec<Diagnostic>,
) -> Result<Option<UnitRows<'a>>, WeftError> {
    let host = target.capabilities();
    let scope = Scope::for_unit(unit);
    let mut rows = Vec::new();
    for artifact in unit.artifacts() {
        // Hooks are validated at load and translated per host, never counted.
        if artifact.kind == ArtifactKind::Hook
            || !artifact.frontmatter.targets.supports(target.id())
        {
            continue;
        }
        // Reference roles resolve parameters through the package inventory.
        let resolved = resolve(artifact, host, scope);
        if !resolved.writes_file() || resolved.is_reference_file() {
            continue;
        }
        let params = selection.get_or_insert_with(|| {
            params::resolve_for_selection(&unit.info().parameters, overrides)
        });
        if admit((unit, artifact), (target, &resolved), params, findings)? {
            rows.push((artifact, resolved));
        }
    }
    Ok(match selection {
        Some(params) if !rows.is_empty() => Some((unit, params.values.clone(), rows)),
        _ => None,
    })
}

/// Select the artifact's `targets.<host>` view and check it against the host, reporting its
/// advisories and any rejection before the artifact's line would print, so the remaining
/// artifacts are still counted. Values behind a failed parameter stay unchecked, and a unit
/// whose parameters failed admits nothing.
fn admit(
    (unit, artifact): (Unit<'_>, &Artifact),
    (target, resolved): (&dyn Target, &Resolved<'_>),
    params: &SelectionParams,
    findings: &mut Vec<Diagnostic>,
) -> Result<bool, WeftError> {
    let (view, selected_findings) = admit_overrides(target, unit, artifact, resolved, params);
    findings.extend(selected_findings);
    let Some(view) = view else {
        return Ok(false);
    };
    if let Err(error) =
        weaft_core::profiles::resolve(artifact, unit.info(), target.capabilities(), &view)
    {
        findings.push(
            Diagnostic::error(&rules::WLT001, error)
                .with_host(target.id())
                .with_plugin(unit.plugin_name())
                .with_artifact(artifact.kind, &artifact.frontmatter.name),
        );
        return Ok(false);
    }
    match target.validate_artifact(artifact, &view) {
        Ok(()) => Ok(true),
        Err(error) => {
            findings.push(restriction_finding(
                error,
                artifact,
                unit.plugin_name(),
                &unit.project.root,
            )?);
            Ok(false)
        },
    }
}
