//! Checks every compiling command runs before its host loop.

use crate::compile::input::CompileInput;
use crate::compile::logical_duplicates::logical_duplicates;
use crate::compile::pipeline::{selection_findings, unit_params};
use crate::diagnostics::{report, report_param_errors};
use std::collections::BTreeSet;
use weaft_core::ir::Project;
use weaft_targets::Target;

/// The collection-wide duplicate gate also reports findings from each distinct selected host.
pub(crate) fn report_logical_duplicates(input: &CompileInput<'_>, targets: &[&dyn Target]) -> bool {
    if !input.project.is_collection() {
        return false;
    }
    let duplicates = logical_duplicates(input.project, targets, input.overrides);
    if duplicates.is_empty() {
        return false;
    }
    let mut diags = input.project.warnings.clone();
    diags.extend(duplicates);
    let mut param_errors = Vec::new();
    let mut seen = BTreeSet::new();
    for &target in targets {
        if seen.insert(target.id()) {
            let (findings, errors) = selection_findings(input, target, false);
            diags.extend(findings);
            param_errors.extend(errors);
        }
    }
    report(&diags);
    report_param_errors(&param_errors);
    true
}

/// Resolve a flat project's parameters against `--param` up front, before target selection, so a
/// bad override fails first, exactly where it always has. Collections resolve per unit inside
/// [`compile_target`](crate::compile::pipeline::compile_target).
pub(crate) fn validate_flat_params(
    project: &Project,
    overrides: &[(String, String)],
) -> miette::Result<()> {
    if !project.is_collection() {
        unit_params(project.units()[0], overrides)?;
    }
    Ok(())
}

/// Retain the upfront flat-project error along with independent selected findings.
pub(crate) fn validate_flat_compile_params(
    input: &mut CompileInput<'_>,
    targets: impl Iterator<Item = &'static dyn Target>,
) -> miette::Result<()> {
    if !input.project.is_collection() {
        match unit_params(input.project.units()[0], input.overrides) {
            Ok(values) => input.flat_params = Some(values),
            Err(error) => {
                let mut seen = BTreeSet::new();
                for target in targets.filter(|target| seen.insert(target.id())) {
                    let (findings, _) = selection_findings(input, target, true);
                    report(&findings);
                }
                return Err(error);
            },
        }
    }
    Ok(())
}
