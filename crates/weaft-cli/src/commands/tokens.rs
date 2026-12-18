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

use super::build::{select_targets, validate_flat_params};
use super::pipeline::{guard_findings, parse_overrides, restriction_finding, unit_params};
use super::plugin_filter::{PluginArgs, PluginFilter};
use super::report;
use std::path::Path;
use std::process::ExitCode;
use weaft_core::companions::SourceDiscovery;
use weaft_core::compile::{self, RenderCtx};
use weaft_core::diag::WeftError;
use weaft_core::ir::{Artifact, Unit};
use weaft_core::lint;
use weaft_core::overrides;
use weaft_core::params::ParamValues;
use weaft_core::pipeline::map::mapped_value_findings;
use weaft_core::pipeline::resolve::{Resolved, Scope, resolve};
use weaft_hosts::budget::{Budget, BudgetUnit};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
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
    validate_flat_params(&project, &overrides)?;
    let targets = select_targets(&project, args.target.as_deref())?;
    report(&project.warnings);

    let sources = SourceDiscovery::new(&project);
    let mut rejected = false;
    for target in targets {
        let host = target.capabilities();
        println!("{} ({}):", host.display_name, host.id);

        // Admit every countable artifact before any render, so a later template error cannot hide
        // an independent guard finding or advisory.
        let mut admitted = Vec::new();
        for unit in project.units() {
            if !filter.includes(unit.plugin_name()) {
                continue;
            }
            if unit.plugin_name().is_some()
                && !lint::unit_hosts(unit).iter().any(|h| h.id == host.id)
            {
                continue;
            }
            let scope = Scope::for_unit(unit);
            let mut params: Option<ParamValues> = None;
            let mut rows = Vec::new();
            for artifact in unit.artifacts() {
                // Hooks are validated at load and translated per host, never counted.
                if artifact.kind == ArtifactKind::Hook
                    || !artifact.frontmatter.targets.supports(target.id())
                {
                    continue;
                }
                // Gate on placement: only report budgets for artifacts that write a file on this
                // host and scope (Drop, Pending and Inline produce no standalone file).
                let resolved = resolve(artifact, host, scope);
                if !resolved.writes_file() {
                    continue;
                }
                let resolved_params = match &params {
                    Some(p) => p,
                    None => params.insert(unit_params(unit, &overrides)?),
                };
                if admit(unit, artifact, target, &resolved, resolved_params)? {
                    rows.push((artifact, resolved));
                } else {
                    rejected = true;
                }
            }
            if let Some(params) = params {
                admitted.push((unit, params, rows));
            }
        }
        print_rows(&admitted, host, &sources)?;
        println!();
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

/// One unit's resolved parameters and the artifacts it admitted on a host.
type UnitRows<'a> = (Unit<'a>, ParamValues, Vec<(&'a Artifact, Resolved<'a>)>);

/// Render and print the admitted rows of one host, grouped under their units' parameters.
fn print_rows(
    admitted: &[UnitRows<'_>],
    host: &HostCapabilities,
    sources: &SourceDiscovery,
) -> miette::Result<()> {
    for (unit, params, rows) in admitted {
        let ctx = RenderCtx::with_sources(*unit, host, params, sources);
        for (artifact, resolved) in rows {
            let body = compile::render(artifact, &ctx)?;
            let label = match unit.plugin_name() {
                Some(plugin) => format!("[{plugin}] {}", artifact_label(artifact)),
                None => artifact_label(artifact),
            };
            print_line(&label, &body, resolved.cell.budget, host);
        }
    }
    Ok(())
}

/// Select the artifact's `targets.<host>` view and check it against the host, reporting its
/// advisories and any rejection before the artifact's line would print, so the remaining
/// artifacts are still counted.
fn admit(
    unit: Unit<'_>,
    artifact: &Artifact,
    target: &dyn Target,
    resolved: &Resolved<'_>,
    params: &ParamValues,
) -> Result<bool, WeftError> {
    let plugin = unit.plugin_name();
    let view = match overrides::select(artifact, target.id(), &unit.info().parameters, params) {
        Ok(view) => view,
        Err(errors) => {
            report(
                &errors
                    .into_iter()
                    .map(|e| {
                        e.with_plugin(plugin)
                            .with_project_source(&artifact.source_path, &unit.project.root)
                    })
                    .collect::<Vec<_>>(),
            );
            return Ok(false);
        },
    };
    report(&mapped_value_findings(
        resolved,
        artifact,
        &view,
        &unit.project.root,
    ));
    let guard = guard_findings(target, unit, artifact, &view);
    if !guard.is_empty() {
        report(&guard);
        return Ok(false);
    }
    match target.validate_artifact(artifact, &view) {
        Ok(()) => Ok(true),
        Err(error) => {
            report(&[restriction_finding(
                error,
                artifact,
                plugin,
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
