//! `weaft tokens` — report token usage per target.
//!
//! NOTE: token counts are tokenizer **approximations** (Claude's real tokenizer is not
//! public; weaft uses `cl100k_base`). Budgets (8000/6000) are weaft **heuristics**, not
//! host-documented limits. Treat the numbers as guidance, not billing accuracy.
//!
//! Per-artifact reporting is gated on the **placement resolver**: a line is printed
//! only when `resolved.writes_file()` is true, i.e. only for artifacts the host
//! actually emits. Reporting a budget for a file that is never produced would be dishonest, so a
//! artifact targeting a dropped cell is omitted. The budget unit is
//! taken from the resolved cell, so byte budgets are labeled distinctly from token budgets.
//! Package roles use the final output inventory and are counted once per authored source.

mod admit;
mod roles;
mod rows;

use self::admit::admit_unit;
use self::roles::print_reference_roles;
use self::rows::{TokenRowReport, print_rows};
use crate::compile::input::CompileInput;
use crate::compile::load;
use crate::compile::name_findings::shared_name_findings;
use crate::compile::plugin_filter::{PluginArgs, PluginFilter};
use crate::compile::preselect::parse_overrides;
use crate::compile::token_inventory::compile_token_roles;
use crate::diagnostics::report;
use crate::preflight::validate_flat_params;
use crate::target_selection::{TargetLookup, select_targets};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;
use weaft_core::ir::{Unit, unit_hosts};
use weaft_core::params::{self, SelectionParams};
use weaft_targets::Target;

/// Report token usage per target.
///
/// Counts are tokenizer approximations and budgets are weaft heuristics, not
/// host-documented limits — see the module docs.
#[derive(clap::Args)]
pub struct Args {
    /// Report only this target id (default: every supported target).
    #[arg(long)]
    pub target: Option<String>,
    /// Override a declared parameter, repeatable: `--param key=value`.
    #[arg(long = "param", value_name = "KEY=VALUE")]
    pub params: Vec<String>,
    #[command(flatten)]
    pub plugins: PluginArgs,
}

pub fn run(manifest: &Path, args: &Args) -> miette::Result<ExitCode> {
    run_with_targets(manifest, args, weaft_targets::target_for_host)
}

pub(super) fn run_with_targets(
    manifest: &Path,
    args: &Args,
    lookup: TargetLookup,
) -> miette::Result<ExitCode> {
    let project = load(manifest)?;
    let filter = PluginFilter::from_names(&project, args.plugins.names())?;
    let overrides = parse_overrides(&args.params)?;
    let targets = select_targets(&project, args.target.as_deref(), lookup);
    if targets.is_err() {
        // A bad flat override still fails before an unknown target, as it always has.
        validate_flat_params(&project, &overrides)?;
    }
    let targets = targets?;
    report(&project.warnings);

    let input = CompileInput::new(&project, &overrides, false, &filter);
    let units = project.units();
    // Each unit's parameters, resolved on first use. A failed unit keeps its known values, so
    // its independent findings still report while it prints no rows (ADR-0035 D2).
    let mut selections: Vec<Option<SelectionParams>> = units.iter().map(|_| None).collect();
    if !project.is_collection() {
        // A flat project's parameters fail even when nothing on any host is counted.
        selections[0] = Some(params::resolve_for_selection(
            &units[0].info().parameters,
            &overrides,
        ));
    }
    let mut rejected = false;
    let mut render_parameter_errors = BTreeMap::new();
    let mut inventory_parameter_errors = BTreeMap::new();
    for target in targets {
        let host = target.capabilities();
        println!("{} ({}):", host.display_name, host.id);

        let mut findings = Vec::new();
        let selected = input.selected_project(host, &mut findings);
        findings.extend(shared_name_findings(&project, Some(host.id)));
        let scoped = selected.as_ref().map(|project| input.for_project(project));
        let input = scoped.as_ref().unwrap_or(&input);
        rejected |= report(&findings).has_errors();
        let mut rows = print_ordinary_rows(input, target, &input.project.units(), &mut selections)?;
        rejected |= rows.rejected;
        for (owner, error) in std::mem::take(&mut rows.parameter_errors) {
            render_parameter_errors.entry(owner).or_insert(error);
        }
        if project.is_collection() && host.has_reference_roles() {
            let mut inventory = compile_token_roles(input, target);
            inventory_parameter_errors.append(&mut inventory.parameter_errors);
            rejected |= print_reference_roles(input, target, inventory, rows);
        } else {
            rejected |= report(&rows.findings).has_errors();
        }
        println!();
    }
    rejected |= report_parameter_errors(
        selections,
        render_parameter_errors,
        inventory_parameter_errors,
    );

    println!(
        "note: token counts are tokenizer approximations and token budgets are weaft heuristics. Byte counts measure rendered bodies."
    );
    Ok(if rejected {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn print_ordinary_rows(
    input: &CompileInput<'_>,
    target: &dyn Target,
    units: &[Unit<'_>],
    selections: &mut [Option<SelectionParams>],
) -> miette::Result<TokenRowReport> {
    let host = target.capabilities();
    let mut admitted = Vec::new();
    let mut rows = TokenRowReport::default();
    for (unit, selection) in units.iter().copied().zip(selections) {
        if !input.filter.includes(unit.plugin_name()) {
            continue;
        }
        if unit.plugin_name().is_some() && !unit_hosts(unit).iter().any(|h| h.id == host.id) {
            continue;
        }
        admitted.extend(admit_unit(
            unit,
            selection,
            target,
            input.overrides,
            &mut rows.findings,
        )?);
    }
    print_rows(&admitted, host, input, &mut rows)?;
    Ok(rows)
}

fn report_parameter_errors(
    selections: Vec<Option<SelectionParams>>,
    mut render_errors: BTreeMap<usize, miette::Report>,
    mut inventory_errors: BTreeMap<usize, miette::Report>,
) -> bool {
    let mut rejected = false;
    for (index, selection) in selections.into_iter().enumerate() {
        let error = selection
            .and_then(|selection| selection.error)
            .map(miette::Report::from)
            .or_else(|| render_errors.remove(&index))
            .or_else(|| inventory_errors.remove(&index));
        if let Some(error) = error {
            eprintln!("{error:?}");
            rejected = true;
        }
    }
    rejected
}
