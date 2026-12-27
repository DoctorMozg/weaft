//! Selection before any render: override views, parameters and the findings they raise.

use super::findings::{drop_warning, extend_guard_findings, retains};
use super::input::{CompileInput, unit_supports_host};
use super::name_findings::failed_host_companion_names;
use super::state::Selection;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Artifact, Unit};
use weaft_core::params::{self, ParamValues, SelectionParams};
use weaft_core::pipeline::guards::{self, GuardCheckInput};
use weaft_core::pipeline::map::mapped_value_findings;
use weaft_core::pipeline::overrides::{self, OverrideView};
use weaft_core::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_targets::Target;

/// What a preselection reports beyond the views it keeps.
#[derive(Clone, Copy)]
pub(super) struct PreselectScope {
    pub(super) linting: bool,
    pub(super) report_drops: bool,
    pub(super) check_guards: bool,
}

/// The override findings `target` retains for its selected artifacts, without rendering, for a
/// project-level failure that stops before compile (ADR-0030 D6, ADR-0039 D7).
pub(crate) fn selection_findings(
    input: &CompileInput<'_>,
    target: &dyn Target,
    flat_params_failed: bool,
) -> (Vec<Diagnostic>, Vec<miette::Report>) {
    let mut diags = Vec::new();
    let selected = input.selected_project(target.capabilities(), &mut diags);
    let scoped = selected.as_ref().map(|project| input.for_project(project));
    let input = scoped.as_ref().unwrap_or(input);
    let (mut selection, findings) = preselect_units(
        input,
        target,
        PreselectScope {
            linting: false,
            report_drops: false,
            check_guards: false,
        },
    );
    diags.extend(findings);
    diags.retain(|d| retains(input.filter, d));
    // A flat failure is already known even if no artifact needed parameters during selection.
    if flat_params_failed || selection.has_errors() {
        diags.extend(failed_host_companion_names(input, target.capabilities()));
    }
    (diags, selection.take_errors())
}

pub(super) fn should_render(resolved: &Resolved<'_>, included: bool, in_plugin: bool) -> bool {
    match resolved.placement {
        Placement::Inline => included && in_plugin,
        Placement::Package | Placement::Project => included || resolved.layout.merge,
        Placement::Drop | Placement::Pending => false,
    }
}

/// Selection per unit and the findings it raises, before any render can stop the host.
pub(super) fn preselect_units(
    input: &CompileInput<'_>,
    target: &dyn Target,
    scope: PreselectScope,
) -> (Selection, Vec<Diagnostic>) {
    let host = target.capabilities();
    let mut selection = Selection::default();
    let mut diags = Vec::new();
    for (index, unit) in input.project.units().into_iter().enumerate() {
        let plugin = unit.plugin_name();
        let included = input.filter.includes(plugin);
        if !unit_supports_host(unit, host.id) {
            continue;
        }
        let has_native_hooks = unit
            .plugin
            .is_some_and(|plugin| plugin.manifest.native_hooks.contains_key(host.id));
        let resolve_params = || selection_params(input, unit, scope.linting, included);
        let has_workflows = unit
            .plugin
            .is_some_and(|p| !p.root_files.workflows.is_empty())
            && host.package.is_some_and(|spec| spec.workflows);
        let mut params = (included && (has_native_hooks || has_workflows)).then(resolve_params);
        for (position, artifact) in unit.artifacts().iter().enumerate() {
            if !artifact.frontmatter.targets.supports(host.id)
                || (has_native_hooks && artifact.kind == ArtifactKind::Hook)
            {
                continue;
            }
            let resolved = resolve(artifact, host, Scope::for_unit(unit));
            if scope.report_drops && included && resolved.placement == Placement::Drop {
                diags.push(drop_warning(artifact, host.id).with_plugin(plugin));
            }
            if !should_render(&resolved, included, plugin.is_some()) {
                continue;
            }
            let params = params.get_or_insert_with(resolve_params);
            let (view, findings) = admit_overrides(target, unit, artifact, &resolved, params);
            diags.extend(findings);
            if let Some(view) = view {
                if scope.check_guards && !resolved.is_reference_file() {
                    let guard_findings =
                        check_artifact_guards(host, unit, artifact, &resolved, (&view, params));
                    extend_guard_findings(&mut diags, guard_findings, input.strict_migration);
                }
                selection.insert_view(index, position, view);
            }
        }
        if let Some(params) = params {
            let resolved = match params.error {
                Some(error) => Err(error.into()),
                None => Ok(params.values),
            };
            selection.insert_params(index, resolved);
        }
    }
    (selection, diags)
}

fn selection_params(
    input: &CompileInput<'_>,
    unit: Unit<'_>,
    linting: bool,
    included: bool,
) -> SelectionParams {
    match &input.flat_params {
        Some(values) => SelectionParams {
            values: values.clone(),
            unresolved: Default::default(),
            error: None,
        },
        None => params::resolve_for_selection(
            &unit.info().parameters,
            &input.selection_overrides(linting, included),
        ),
    }
}

fn check_artifact_guards(
    host: &HostCapabilities,
    unit: Unit<'_>,
    artifact: &Artifact,
    resolved: &Resolved<'_>,
    (view, params): (&OverrideView, &SelectionParams),
) -> Vec<Diagnostic> {
    let claude_activation = overrides::select_claude_activation_candidates(
        artifact,
        &unit.info().parameters,
        &params.values,
        &params.unresolved,
    );
    guards::check_guards(&GuardCheckInput {
        resolved,
        host,
        artifact,
        view,
        claude_activation: &claude_activation,
        root: &unit.project.root,
    })
}

/// Select known overrides and retain independent findings before deciding whether to render
/// (ADR-0030 D6, ADR-0035 D2).
pub(crate) fn admit_overrides(
    target: &dyn Target,
    unit: Unit<'_>,
    artifact: &Artifact,
    resolved: &Resolved<'_>,
    params: &SelectionParams,
) -> (Option<OverrideView>, Vec<Diagnostic>) {
    let (view, errors) = overrides::select_resolved_for_diagnostics(
        artifact,
        resolved,
        &unit.info().parameters,
        &params.values,
        &params.unresolved,
    );
    let attribute = |finding: Diagnostic| {
        finding
            .with_plugin(unit.plugin_name())
            .with_project_source(&artifact.source_path, &unit.project.root)
    };
    let mut findings: Vec<_> = errors.into_iter().map(attribute).collect();
    let valid = findings.is_empty();
    if let Some(view) = &view {
        findings.extend(mapped_value_findings(
            resolved,
            artifact,
            view,
            &unit.project.root,
        ));
    }
    let guards = match &view {
        Some(view) if valid => target.preflight(artifact, view),
        _ => target.preflight(artifact, &overrides::authored_view(artifact, target.id())),
    };
    let admitted = valid && guards.is_empty() && params.error.is_none();
    findings.extend(guards.into_iter().map(attribute));
    (view.filter(|_| admitted), findings)
}

/// Parse raw `--param key=value` flags; values are coerced per unit by [`unit_params`].
pub(crate) fn parse_overrides(raw: &[String]) -> miette::Result<Vec<(String, String)>> {
    Ok(raw
        .iter()
        .map(|r| params::parse_override(r))
        .collect::<Result<Vec<_>, _>>()?)
}

/// The parameter values `unit` renders with: its declared parameters, each overridden by
/// `--param` (coerced where the unit declares the name, a plain string where it does not).
pub(crate) fn unit_params(
    unit: Unit<'_>,
    overrides: &[(String, String)],
) -> miette::Result<ParamValues> {
    Ok(params::resolve(&unit.info().parameters, overrides)?)
}

#[cfg(test)]
#[path = "preselect_tests.rs"]
mod tests;
