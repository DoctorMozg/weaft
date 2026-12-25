//! Render the admitted artifacts and print one usage line each.

use super::admit::UnitRows;
use crate::compile::findings::artifact_token_render_error;
use crate::compile::findings::dependency_role_findings;
use crate::compile::input::CompileInput;
use crate::compile::locations::companion_skill_dir;
use crate::console::{errln, outln};
use std::collections::BTreeMap;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::ir::{Artifact, Unit};
use weaft_core::render::{self, RenderCtx};
use weaft_core::render::{DependencyParameterError, RoleLookup};
use weaft_hosts::budget::{Budget, BudgetUnit};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::tokens;

#[derive(Default)]
pub(super) struct TokenRowReport {
    pub(super) rejected: bool,
    pub(super) findings: Vec<Diagnostic>,
    pub(super) parameter_errors: BTreeMap<usize, miette::Report>,
    pub(super) reported_raw_includes: Vec<Diagnostic>,
}

/// Render the admitted rows and retain their role diagnostics for the inventory report.
pub(super) fn print_rows(
    admitted: &[UnitRows<'_>],
    host: &HostCapabilities,
    input: &CompileInput<'_>,
    pending: &mut TokenRowReport,
) -> miette::Result<()> {
    let sources = input.sources();
    let overrides = input.overrides;
    for (unit, params, rows) in admitted {
        let token_accounting = unit.plugin.is_some() && host.has_reference_roles();
        let lookup = if token_accounting {
            RoleLookup::for_tokens(*unit, host, params, overrides)
        } else {
            RoleLookup::new(*unit, host, params, overrides)
        };
        let ctx = lookup.ctx_with_sources(sources);
        for (artifact, resolved) in rows {
            let body = match render::render_scoped(artifact, &ctx) {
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
                    if token_accounting && render::is_raw_variant_include(&error) {
                        pending
                            .reported_raw_includes
                            .push(artifact_token_render_error(
                                &error,
                                artifact,
                                resolved,
                                ctx.project_root,
                            ));
                    }
                    errln!("{:?}", miette::Report::from(error));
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
                && companion_skill_dir(*unit, resolved, &artifact.frontmatter.name).is_some()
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
    let scoped = lookup.ctx_with_sources(&probe.sources);
    for (_, candidate) in probe.discovery.variants.select(ctx.host.id) {
        if let Some(file) = candidate.filter(|file| file.is_markdown()) {
            if let Err(error) = render::render_companion_scoped(owner, file, &scoped) {
                if render::is_operation_failure(&error) {
                    return Err(error.into());
                }
            }
        }
    }
    Ok(())
}

/// Display label for an artifact line: the bare name for skills, name plus kind tag otherwise, so
/// a mixed-kind report stays readable (e.g. `code-reviewer (subagent)`).
pub(super) fn artifact_label(artifact: &Artifact) -> String {
    match artifact.kind {
        ArtifactKind::Skill => artifact.frontmatter.name.clone(),
        kind => format!("{} ({})", artifact.frontmatter.name, kind.serde_name()),
    }
}

/// Print one usage line. The budget unit comes from the resolved cell: a token budget reports
/// `tokens/limit (pct%)`; a byte budget reports `bytes/limit bytes (pct%)` so the byte axis is
/// labeled distinctly (C-BUDGET-HONESTY); a budgetless cell reports the token count only.
pub(super) fn print_line(name: &str, body: &str, budget: Option<Budget>, host: &HostCapabilities) {
    match budget.map(|b| (b.unit, b.limit)) {
        Some((BudgetUnit::Tokens(tk), limit)) => {
            let count = tokens::count(body, tk);
            let pct = (count as f64 / limit as f64) * 100.0;
            outln!("  {name}: {count}/{limit} ({pct:.0}%)");
        },
        Some((BudgetUnit::Bytes, limit)) => {
            let bytes = body.len();
            let pct = (bytes as f64 / limit as f64) * 100.0;
            outln!("  {name}: {bytes}/{limit} bytes ({pct:.0}%)");
        },
        None => {
            let count = tokens::count(body, host.tokenizer);
            outln!("  {name}: {count} (no budget)");
        },
    }
}
