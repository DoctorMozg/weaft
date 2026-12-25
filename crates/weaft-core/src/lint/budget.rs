//! Token-budget lint. Renders each present artifact for each supported host and compares the
//! token count against that `(host, kind)` cell's soft token budget. Also surfaces render
//! failures (including undefined `host.*` references caught by strict-undefined mode) as hard
//! errors.
//!
//! Core keeps **only** the soft-token branch: the hard-byte cap needs the merged
//! emitted bytes, which core cannot see, so it is enforced in `weaft-cli/merge_and_check`. The
//! per-artifact gate is the kind-cell disposition — an artifact a host drops (e.g. an agents-md
//! subagent) is skipped here, exactly as it is at emit time — not the legacy `supports_subagents`
//! bool.
//!
//! Budgets are weaft heuristics, not host-documented limits (see `capability.rs`).

use crate::companions::SourceDiscovery;
use crate::compile::{self, RenderCtx};
use crate::diag::Diagnostic;
use crate::dispatch::RoleLookup;
use crate::ir::{Artifact, Project, Unit};
use crate::params;
use crate::pipeline::resolve::{Scope, resolve};
use weaft_hosts::budget::{Budget, BudgetUnit};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules;
use weaft_hosts::tokens;

/// Fraction of the budget at which a warning fires.
const WARN_AT: f64 = 0.80;

pub fn check(
    project: &Project,
    include: &dyn Fn(Option<&str>) -> bool,
    sources: &SourceDiscovery,
) -> Vec<Diagnostic> {
    let conditions = super::Conditions::evaluate(project, &super::registered_host, include);
    let mut out = check_with_host_view(
        project,
        include,
        sources,
        &super::registered_host,
        &conditions,
    );
    out.extend(conditions.errors);
    out
}

pub(super) fn check_with_host_view(
    project: &Project,
    include: &dyn Fn(Option<&str>) -> bool,
    sources: &SourceDiscovery,
    host_view: super::HostView<'_>,
    conditions: &super::Conditions<'_>,
) -> Vec<Diagnostic> {
    // A bad project-level value is reported once, untagged, rather than again by every plugin
    // that inherits it; a plugin unit then reports only its own parameter errors.
    if let Err(e) = params::resolve(&project.info.parameters, conditions.overrides) {
        return vec![Diagnostic::error(&rules::WLT001, e.to_string())];
    }
    project
        .units()
        .into_iter()
        .filter(|unit| include(unit.plugin_name()))
        .flat_map(|unit| {
            let hosts: Vec<_> = crate::ir::unit_hosts(unit)
                .into_iter()
                .map(host_view)
                .collect();
            check_unit(unit, sources, &hosts, conditions)
                .into_iter()
                .map(move |d| d.with_plugin(unit.plugin_name()))
        })
        .collect()
}

/// The pass for one unit; [`super::per_unit`] tags each finding with the unit's plugin.
fn check_unit(
    unit: Unit<'_>,
    sources: &SourceDiscovery,
    hosts: &[&HostCapabilities],
    conditions: &super::Conditions<'_>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let overrides = conditions.overrides;

    let resolved = match params::resolve(&unit.info().parameters, overrides) {
        Ok(p) => p,
        Err(e) => {
            out.push(Diagnostic::error(&rules::WLT001, e.to_string()));
            return out;
        },
    };

    let scope = Scope::for_unit(unit);
    let lookups: Vec<_> = hosts
        .iter()
        .map(|&host| (host, RoleLookup::new(unit, host, &resolved, overrides)))
        .collect();
    for artifact in unit.artifacts() {
        for (host, lookup) in &lookups {
            if !artifact.frontmatter.targets.supports(host.id)
                || !conditions.includes(artifact, host)
            {
                continue;
            }
            let cell = resolve(artifact, host, scope);
            // Only artifacts that write a file on this host and scope are checked for soft
            // token budgets (Drop, Pending and Inline write no standalone file).
            if !cell.writes_file() {
                continue;
            }
            // Only the soft-token branch lives in core; a `Bytes`+`Hard` cell (codex AGENTS.md)
            // is checked on the merged file in `weaft-cli`, not here.
            let Some(budget) = soft_token_budget(cell.cell.budget) else {
                continue;
            };
            match compile::render_scoped(
                artifact,
                &RenderCtx::with_sources(unit, host, &resolved, sources),
                lookup,
            ) {
                Ok(body) => out.extend(check_one(artifact, host.id, &budget, &body)),
                Err(e) => out.push(render_error(artifact, host.id, &e)),
            }
        }
    }

    out
}

/// The cell's budget if it is a soft *token* budget, else `None`. Byte budgets (checked in the
/// cli merge stage) and hard budgets are not the core lint's concern.
fn soft_token_budget(budget: Option<Budget>) -> Option<Budget> {
    let budget = budget?;
    matches!(budget.unit, BudgetUnit::Tokens(_)).then_some(budget)
}

/// Build the soft-token diagnostic for one rendered body, or `None` if it is comfortably within
/// budget. The over-budget rule escalates under strict lint, while the 80–100% advisory stays a warning.
fn check_one(
    artifact: &Artifact,
    host_id: &str,
    budget: &Budget,
    body: &str,
) -> Option<Diagnostic> {
    let BudgetUnit::Tokens(tokenizer) = budget.unit else {
        return None; // not a token budget; nothing for the soft-token lint to do
    };
    let limit = budget.limit;
    let count = tokens::count(body, tokenizer);
    let pct = count as f64 / limit as f64;

    if count > limit {
        let msg = format!(
            "{count}/{limit} tokens ({:.0}%) — over the {host_id} budget",
            pct * 100.0
        );
        Some(
            Diagnostic::warning(&rules::WLB001, msg)
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_host(host_id)
                .with_help("trim the body or move detail into assets/ (Claude) or fragments"),
        )
    } else if pct >= WARN_AT {
        Some(
            Diagnostic::warning(
                &rules::WLB002,
                format!(
                    "{count}/{limit} tokens ({:.0}%) — approaching budget",
                    pct * 100.0
                ),
            )
            .with_artifact(artifact.kind, &artifact.frontmatter.name)
            .with_host(host_id),
        )
    } else {
        None
    }
}

fn render_error(artifact: &Artifact, host_id: &str, e: &crate::diag::WeftError) -> Diagnostic {
    Diagnostic::error(&rules::WLT001, format!("{e}"))
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_host(host_id)
        .with_help("check `host.*` references and `{% include %}` paths")
}

#[cfg(test)]
#[path = "budget_tests.rs"]
mod tests;
