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

use super::build::{
    Member, TargetLookup, filesystem_member_path, select_targets, validate_flat_params,
};
use super::pipeline::{
    CompileInput, TokenInventory, admit_overrides, artifact_token_render_error,
    compile_token_roles, dependency_role_findings, finish_target_with_collisions,
    has_reference_roles, parse_overrides, restriction_finding, same_role_finding,
    shared_name_findings,
};
use super::plugin_filter::{PluginArgs, PluginFilter};
use super::report;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use weaft_core::compile::{self, RenderCtx};
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::dispatch::{DependencyParameterError, RoleLookup};
use weaft_core::ir::{Artifact, Project, Unit};
use weaft_core::lint;
use weaft_core::params::{self, ParamValues, SelectionParams};
use weaft_core::pipeline::resolve::{Resolved, Scope, resolve};
use weaft_hosts::budget::{Budget, BudgetUnit};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;
use weaft_hosts::tokens;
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
    let project = super::load(manifest)?;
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
        if project.is_collection() && has_reference_roles(host) {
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
        if unit.plugin_name().is_some() && !lint::unit_hosts(unit).iter().any(|h| h.id == host.id) {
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

/// One unit's resolved parameters and the artifacts it admitted on a host.
type UnitRows<'a> = (Unit<'a>, ParamValues, Vec<(&'a Artifact, Resolved<'a>)>);

/// Admit `unit`'s countable artifacts on `target` before any render, so a later template error
/// cannot hide an independent guard finding or advisory.
fn admit_unit<'a>(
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

#[derive(Default)]
struct TokenRowReport {
    rejected: bool,
    findings: Vec<Diagnostic>,
    parameter_errors: BTreeMap<usize, miette::Report>,
    reported_raw_includes: Vec<Diagnostic>,
}

/// Render the admitted rows and retain their role diagnostics for the inventory report.
fn print_rows(
    admitted: &[UnitRows<'_>],
    host: &HostCapabilities,
    input: &CompileInput<'_>,
    pending: &mut TokenRowReport,
) -> miette::Result<()> {
    let sources = input.sources();
    let overrides = input.overrides;
    for (unit, params, rows) in admitted {
        let ctx = RenderCtx::with_sources(*unit, host, params, sources);
        let token_accounting = unit.plugin.is_some() && has_reference_roles(host);
        let lookup = if token_accounting {
            RoleLookup::for_tokens(*unit, host, params, overrides)
        } else {
            RoleLookup::new(*unit, host, params, overrides)
        };
        for (artifact, resolved) in rows {
            let body = match compile::render_scoped(artifact, &ctx, &lookup) {
                Ok(body) => body,
                Err(error @ (WeftError::Render { .. } | WeftError::Read { .. })) => {
                    if let Some(cause) = DependencyParameterError::from_render(&error) {
                        let entry = pending.parameter_errors.entry(cause.owner);
                        // Selected source units keep the ordinary parameter diagnostic.
                        if input.filter.includes(Some(&cause.plugin)) {
                            entry.or_insert_with(|| cause.diagnostic().into());
                        } else {
                            entry.or_insert_with(|| error.into());
                        }
                        continue;
                    }
                    if token_accounting && compile::is_raw_variant_include(&error) {
                        pending
                            .reported_raw_includes
                            .push(artifact_token_render_error(
                                &error,
                                artifact,
                                resolved,
                                ctx.project_root,
                            ));
                    }
                    eprintln!("{:?}", miette::Report::from(error));
                    pending.rejected = true;
                    continue;
                },
                Err(error) => return Err(error.into()),
            };
            let label = match unit.plugin_name() {
                Some(plugin) => format!("[{plugin}] {}", artifact_label(artifact)),
                None => artifact_label(artifact),
            };
            if !token_accounting
                && super::pipeline::companion_skill_dir(*unit, resolved, &artifact.frontmatter.name)
                    .is_some()
            {
                check_companion_operations((*unit, artifact), &ctx, sources, &lookup)?;
            }
            print_line(&label, &body, resolved.cell.budget, host);
        }
        pending.findings.extend(lookup.take_warnings());
        pending.findings.extend(dependency_role_findings(&lookup));
    }
    Ok(())
}

// Reference packages already check their companions while discovering reachable roles.
fn check_companion_operations(
    (unit, owner): (Unit<'_>, &Artifact),
    ctx: &RenderCtx<'_>,
    sources: &weaft_core::companions::SourceDiscovery,
    lookup: &RoleLookup<'_>,
) -> miette::Result<()> {
    let probe = sources.token_companion_probe(owner, unit);
    let scoped = RenderCtx::with_sources(unit, ctx.host, ctx.params, &probe.sources);
    for (_, candidate) in probe.discovery.variants.select(ctx.host.id) {
        if let Some(file) = candidate.filter(|file| file.is_markdown()) {
            if let Err(error) = compile::render_companion_scoped(owner, file, &scoped, lookup) {
                if compile::is_operation_failure(&error) {
                    return Err(error.into());
                }
            }
        }
    }
    Ok(())
}

/// Count authored sources after applying the gates owned by their beneficiary or host.
fn print_reference_roles(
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
        eprintln!("{error:?}");
    }
    if !inventory.gates.host_blocked {
        let blocked_packages = inventory
            .gates
            .packages
            .iter()
            .map(|name| weaft_core::plugin::package_root(name))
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
    let (view, selected_findings) = admit_overrides(target, (unit, artifact), resolved, params);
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

/// Display label for an artifact line: the bare name for skills, name plus kind tag otherwise, so
/// a mixed-kind report stays readable (e.g. `code-reviewer (subagent)`).
fn artifact_label(artifact: &Artifact) -> String {
    match artifact.kind {
        ArtifactKind::Skill => artifact.frontmatter.name.clone(),
        kind => format!("{} ({})", artifact.frontmatter.name, kind.serde_name()),
    }
}

/// Print one usage line. The budget unit comes from the resolved cell: a token budget reports
/// `tokens/limit (pct%)`; a byte budget reports `bytes/limit bytes (pct%)` so the byte axis is
/// labeled distinctly (C-BUDGET-HONESTY); a budgetless cell reports the token count only.
fn print_line(name: &str, body: &str, budget: Option<Budget>, host: &HostCapabilities) {
    match budget.map(|b| (b.unit, b.limit)) {
        Some((BudgetUnit::Tokens(tk), limit)) => {
            let count = tokens::count(body, tk);
            let pct = (count as f64 / limit as f64) * 100.0;
            println!("  {name}: {count}/{limit} ({pct:.0}%)");
        },
        Some((BudgetUnit::Bytes, limit)) => {
            let bytes = body.len();
            let pct = (bytes as f64 / limit as f64) * 100.0;
            println!("  {name}: {bytes}/{limit} bytes ({pct:.0}%)");
        },
        None => {
            let count = tokens::count(body, host.tokenizer);
            println!("  {name}: {count} (no budget)");
        },
    }
}
