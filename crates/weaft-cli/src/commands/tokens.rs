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
    filesystem_member_path, select_targets, validate_flat_params, withholds_target,
};
use super::pipeline::{
    CompileInput, CompileOutput, admit_overrides, compile_token_roles, dependency_role_findings,
    finish_target, has_reference_roles, parse_overrides, restriction_finding, root_name_findings,
    same_role_finding,
};
use super::plugin_filter::{PluginArgs, PluginFilter};
use super::report;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;
use weaft_core::companions::SourceDiscovery;
use weaft_core::compile::{self, RenderCtx};
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::dispatch::RoleLookup;
use weaft_core::ir::{Artifact, Unit};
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
    let project = super::load(manifest)?;
    let filter = PluginFilter::from_names(&project, args.plugins.names())?;
    let overrides = parse_overrides(&args.params)?;
    let targets = select_targets(&project, args.target.as_deref());
    if targets.is_err() {
        // A bad flat override still fails before an unknown target, as it always has.
        validate_flat_params(&project, &overrides)?;
    }
    let targets = targets?;
    report(&project.warnings);

    let sources = SourceDiscovery::new(&project);
    let input = CompileInput::with_sources(&project, &overrides, false, &filter, sources.clone());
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
    for target in targets {
        let host = target.capabilities();
        println!("{} ({}):", host.display_name, host.id);

        let mut admitted = Vec::new();
        for (unit, selection) in units.iter().copied().zip(&mut selections) {
            if !filter.includes(unit.plugin_name()) {
                continue;
            }
            if unit.plugin_name().is_some()
                && !lint::unit_hosts(unit).iter().any(|h| h.id == host.id)
            {
                continue;
            }
            let (rows, unit_rejected) = admit_unit(unit, selection, target, &overrides)?;
            rejected |= unit_rejected;
            admitted.extend(rows);
        }
        let rows = print_rows(&admitted, host, &sources, &overrides)?;
        rejected |= rows.rejected;
        if project.is_collection() && has_reference_roles(host) {
            rejected |= !print_reference_roles(&input, target, rows);
        }
        println!();
    }
    for error in selections.into_iter().flatten().filter_map(|s| s.error) {
        eprintln!("{:?}", miette::Report::from(error));
        rejected = true;
    }

    println!(
        "note: token counts are tokenizer approximations and token budgets are weaft heuristics. Byte counts measure rendered bodies."
    );
    Ok(if rejected {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn has_selected_role_candidates(input: &CompileInput<'_>, host: &HostCapabilities) -> bool {
    let params = ParamValues::new();
    input.project.units().into_iter().any(|unit| {
        unit.plugin.is_some()
            && input.filter.includes(unit.plugin_name())
            && unit.info().targets.supports(host.id)
            && !RoleLookup::new(unit, host, &params, input.overrides)
                .claims()
                .is_empty()
    })
}

/// One unit's resolved parameters and the artifacts it admitted on a host.
type UnitRows<'a> = (Unit<'a>, ParamValues, Vec<(&'a Artifact, Resolved<'a>)>);

/// Admit `unit`'s countable artifacts on `target` before any render, so a later template error
/// cannot hide an independent guard finding or advisory. Returns the unit's rows, if any, and
/// whether it rejected an artifact.
fn admit_unit<'a>(
    unit: Unit<'a>,
    selection: &mut Option<SelectionParams>,
    target: &dyn Target,
    overrides: &[(String, String)],
) -> Result<(Option<UnitRows<'a>>, bool), WeftError> {
    let host = target.capabilities();
    let scope = Scope::for_unit(unit);
    let mut rows = Vec::new();
    let mut rejected = false;
    for artifact in unit.artifacts() {
        // Hooks are validated at load and translated per host, never counted.
        if artifact.kind == ArtifactKind::Hook
            || !artifact.frontmatter.targets.supports(target.id())
        {
            continue;
        }
        // Gate on placement: only report budgets for artifacts that write a file on this host and
        // scope (Drop, Pending and Inline produce no standalone file).
        let resolved = resolve(artifact, host, scope);
        if !resolved.writes_file() {
            continue;
        }
        let params = selection.get_or_insert_with(|| {
            params::resolve_for_selection(&unit.info().parameters, overrides)
        });
        if resolved.is_reference_file() {
            continue;
        }
        if admit(unit, artifact, target, &resolved, params)? {
            rows.push((artifact, resolved));
        } else {
            rejected = true;
        }
    }
    let admitted = match selection {
        Some(params) if !rows.is_empty() => Some((unit, params.values.clone(), rows)),
        _ => None,
    };
    Ok((admitted, rejected))
}

#[derive(Default)]
struct TokenRowReport {
    rejected: bool,
    attempted_role: bool,
    role_findings: Vec<Diagnostic>,
}

/// Render the admitted rows and retain their role diagnostics for the inventory report.
fn print_rows(
    admitted: &[UnitRows<'_>],
    host: &HostCapabilities,
    sources: &SourceDiscovery,
    overrides: &[(String, String)],
) -> miette::Result<TokenRowReport> {
    let mut pending = TokenRowReport::default();
    for (unit, params, rows) in admitted {
        let ctx = RenderCtx::with_sources(*unit, host, params, sources);
        let lookup = RoleLookup::new(*unit, host, params, overrides);
        for (artifact, resolved) in rows {
            let body = match compile::render_scoped(artifact, &ctx, &lookup) {
                Ok(body) => body,
                Err(error @ WeftError::Render { .. }) => {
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
            print_line(&label, &body, resolved.cell.budget, host);
        }
        let findings = dependency_role_findings(&lookup);
        if unit.plugin.is_some() && has_reference_roles(host) {
            pending.attempted_role |= !lookup.attempted().is_empty();
            pending.role_findings.extend(findings);
        } else {
            report(&findings.collect::<Vec<_>>());
        }
    }
    Ok(pending)
}

/// Reuse the publication inventory for reference files reached through any rendered Markdown.
fn print_reference_roles(
    input: &CompileInput<'_>,
    target: &dyn Target,
    rows: TokenRowReport,
) -> bool {
    let root_names = root_name_findings(input, target);
    if !has_selected_role_candidates(input, target.capabilities()) {
        return !report(&root_names).has_errors();
    }
    let mut compiled = match compile_token_roles(input, target) {
        Ok(compiled) => compiled,
        Err(failure) => {
            let mut findings = failure.diags;
            findings.extend(root_names);
            merge_row_role_findings(&mut findings, rows.role_findings);
            report(&findings);
            eprintln!("{:?}", failure.error);
            return false;
        },
    };
    let has_emitted_roles = has_emitted_reference_roles(&compiled);
    if !has_emitted_roles && !rows.attempted_role {
        compiled.diags.retain(|d| d.rule() != &rules::WLP019);
    }
    compiled.diags.extend(root_names);
    let (members, mut findings) = finish_target(compiled, input.filter);
    // A role rejected by override selection is already absent from the inventory.
    let withheld = has_emitted_roles && findings.iter().any(withholds_role_rows);
    merge_row_role_findings(&mut findings, rows.role_findings);
    let rejected = report_reference_role_findings(findings, withheld);
    if withheld {
        return false;
    }
    let mut bodies = BTreeMap::new();
    for member in members.values() {
        for source in &member.sources {
            if source.kind == ArtifactKind::Subagent.serde_name() {
                bodies
                    .entry(source.source_path.as_str())
                    .or_insert(&member.contents);
            }
        }
    }
    let host = target.capabilities();
    for unit in input.project.units() {
        let Some(owner) = unit.plugin_name() else {
            continue;
        };
        for artifact in unit.agents() {
            let resolved = resolve(artifact, host, Scope::for_unit(unit));
            let path = artifact
                .source_path
                .strip_prefix(&input.project.root)
                .expect("authored role belongs to the project");
            if let Some(body) = bodies.get(filesystem_member_path(path).as_str()) {
                let body = std::str::from_utf8(body).expect("emitted roles are UTF-8");
                let label = format!("[{owner}] {}", artifact_label(artifact));
                print_line(&label, body, resolved.cell.budget, host);
            }
        }
    }
    !rejected
}

fn has_emitted_reference_roles(compiled: &CompileOutput) -> bool {
    compiled.specs.iter().any(|spec| {
        spec.spec.plugin.is_some()
            && spec
                .source
                .as_ref()
                .is_some_and(|s| s.kind == ArtifactKind::Subagent.serde_name())
    })
}

fn merge_row_role_findings(findings: &mut Vec<Diagnostic>, row_findings: Vec<Diagnostic>) {
    for finding in row_findings {
        if !findings
            .iter()
            .any(|known| same_role_finding(known, &finding))
        {
            findings.push(finding);
        }
    }
}

fn report_reference_role_findings(findings: Vec<Diagnostic>, withheld: bool) -> bool {
    let findings: Vec<_> = findings
        .into_iter()
        .filter(|d| {
            (withheld && withholds_role_rows(d))
                || [&rules::WLT001, &rules::WLP019].contains(&d.rule())
                || ([&rules::WLC016, &rules::WLC017].contains(&d.rule())
                    && is_package_role_finding(d))
        })
        .collect();
    report(&findings).has_errors()
}

fn withholds_role_rows(finding: &Diagnostic) -> bool {
    withholds_target(std::slice::from_ref(finding))
        && (finding.rule() != &rules::WLC016 || !is_package_role_finding(finding))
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
    unit: Unit<'_>,
    artifact: &Artifact,
    target: &dyn Target,
    resolved: &Resolved<'_>,
    params: &SelectionParams,
) -> Result<bool, WeftError> {
    let (view, findings) = admit_overrides(target, (unit, artifact), resolved, params);
    report(&findings);
    let Some(view) = view else {
        return Ok(false);
    };
    match target.validate_artifact(artifact, &view) {
        Ok(()) => Ok(true),
        Err(error) => {
            report(&[restriction_finding(
                error,
                artifact,
                unit.plugin_name(),
                &unit.project.root,
            )?]);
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
