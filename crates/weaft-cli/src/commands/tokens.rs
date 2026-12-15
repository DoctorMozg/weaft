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
use super::pipeline::{parse_overrides, unit_params};
use super::plugin_filter::{PluginArgs, PluginFilter};
use super::report;
use std::path::Path;
use std::process::ExitCode;
use weaft_core::compile::{self, RenderCtx};
use weaft_core::lint;
use weaft_core::params::ParamValues;
use weaft_core::pipeline::resolve::{Placement, Scope, resolve};
use weaft_hosts::budget::{Budget, BudgetUnit};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::tokens;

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

    let input = super::pipeline::CompileInput {
        project: &project,
        overrides: &overrides,
        explicit_target: args.target.is_some(),
        filter: &filter,
    };
    for target in targets {
        let host = target.capabilities();
        let inventory = weaft_core::operations::Inventory::new(&project, host)?;
        println!("{} ({}):", host.display_name, host.id);

        report_units(&input, target, &inventory)?;
        print_roles(&input, target, &inventory)?;
        report(&inventory.take_warnings());
        println!();
    }

    println!(
        "note: token counts are tokenizer approximations and token budgets are weaft heuristics. Byte counts measure rendered bodies."
    );
    Ok(ExitCode::SUCCESS)
}

/// Display label for an artifact line: the bare name for skills, name plus kind tag otherwise, so
/// a mixed-kind report stays readable (e.g. `code-reviewer (subagent)`).
fn artifact_label(artifact: &weaft_core::ir::Artifact) -> String {
    match artifact.kind {
        weaft_hosts::kind::ArtifactKind::Skill => artifact.frontmatter.name.clone(),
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

fn print_roles(
    input: &super::pipeline::CompileInput<'_>,
    target: &dyn weaft_targets::Target,
    inventory: &weaft_core::operations::Inventory,
) -> miette::Result<()> {
    let host = target.capabilities();
    for emission in super::portable_roles::render(input, target, inventory)? {
        print_line(
            &super::build::normalize_separators(&emission.file.relative_path),
            std::str::from_utf8(&emission.file.contents).map_err(|e| miette::miette!("{e}"))?,
            host.kinds
                .get(weaft_hosts::kind::ArtifactKind::Subagent)
                .budget,
            host,
        );
    }
    Ok(())
}

fn report_units(
    input: &super::pipeline::CompileInput<'_>,
    target: &dyn weaft_targets::Target,
    inventory: &weaft_core::operations::Inventory,
) -> miette::Result<()> {
    let host = target.capabilities();
    for unit in input.project.units() {
        if !input.filter.includes(unit.plugin_name()) {
            continue;
        }
        if unit.plugin_name().is_some() && !lint::unit_hosts(unit).iter().any(|h| h.id == host.id) {
            continue;
        }
        let scope = Scope::for_unit(unit);
        let mut params: Option<ParamValues> = None;
        for artifact in unit.artifacts() {
            if !artifact.frontmatter.targets.supports(target.id()) {
                continue;
            }
            // Gate on placement: only report budgets for artifacts that write a file on this
            // host and scope (Drop, Pending and Inline produce no standalone file).
            let resolved = resolve(artifact, host, scope);
            if !resolved.writes_file() && resolved.placement != Placement::Inline {
                continue;
            }
            target.validate_artifact(artifact)?;
            let resolved_params = match &params {
                Some(p) => p,
                None => params.insert(unit_params(unit, input.overrides)?),
            };
            let ctx = RenderCtx::for_unit(unit, host, resolved_params);
            let body = compile::render_with_inventory(artifact, &ctx, Some(inventory))?;
            weaft_core::profiles::resolve(artifact, unit.info(), host)
                .map_err(|error| miette::miette!("{error}"))?;
            if !resolved.writes_file() {
                continue;
            }
            let label = match unit.plugin_name() {
                Some(plugin) => format!("[{plugin}] {}", artifact_label(artifact)),
                None => artifact_label(artifact),
            };
            print_line(&label, &body, resolved.cell.budget, host);
        }
    }
    Ok(())
}
