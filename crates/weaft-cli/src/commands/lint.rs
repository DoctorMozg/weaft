//! `weaft lint` — run all lint passes and report findings.
//!
//! Besides the core lint passes, `lint` runs a **dry-run** of the build pipeline through the same
//! [`finish_target`] path `weaft build` uses: the hard-byte cap (ADR-0005, e.g. codex's
//! 32 KiB `AGENTS.md`) needs the *merged* emitted bytes, which core lint cannot see, so it is
//! enforced here by driving the real merge stage without writing any files. This guarantees `lint`
//! and `build` agree on the byte cap because they exercise one code path, not two.

use super::build::project_targets;
use super::lint_embedded::{self, AuthoredEvidence};
use super::package::logical_duplicates;
use super::pipeline::{COMPILE_OWNED, CompileInput, compile_target, finish_target, unit_params};
use super::plugin_filter::{PluginArgs, PluginFilter};
use super::report;
use std::path::Path;
use std::process::ExitCode;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::lint;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

#[derive(clap::Args)]
pub struct Args {
    /// Treat token-budget overflows and skill-layout warnings as errors (otherwise warnings).
    #[arg(long)]
    pub strict: bool,
    #[command(flatten)]
    pub plugins: PluginArgs,
}

pub fn run(manifest: &Path, args: &Args) -> miette::Result<ExitCode> {
    let mut authored = AuthoredEvidence::default();
    let project = weaft_core::parse::load_project_observing(manifest, &mut |artifact, text| {
        authored.observe(artifact, text);
    })?;
    let filter = PluginFilter::from_names(&project, args.plugins.names())?;

    let mut diags = lint::collect(&project, args.strict, &|p| filter.includes(p));
    let profiles = lint::profiles(&project);
    if project.is_collection() {
        diags.extend(logical_duplicates(&project));
    }
    let mut dry = dry_run(&project, &filter, &diags, &profiles);
    dry.extend(authored.findings(&project, &filter, &profiles));

    lint::apply_config(&project, &mut diags);
    lint::apply_config_rules(&project, &mut dry);
    diags.extend(dry);

    let tally = report(&diags);
    if diags.is_empty() {
        eprintln!("no issues found");
    } else {
        eprintln!("{} error(s), {} warning(s)", tally.errors, tally.warnings);
    }

    Ok(if tally.has_errors() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// Drive the build pipeline's finish stage for every target the project compiles for, returning
/// non-core diagnostics (such as the hard-byte cap) without writing any files.
///
/// This reuses [`compile_target`] + [`finish_target`] verbatim, so the hard-byte cap activates
/// for `lint` exactly when it activates for `build` — including for any host (e.g. codex) whose
/// backend is registered later. Rules listed in [`COMPILE_OWNED`] are dropped here because the
/// core `targets` lint already emits them, avoiding double-reporting.
///
/// The dry-run never aborts the lint report: a render failure (a strict-undefined `host.*`, a
/// missing `{% include %}`) is collected as a diagnostic and the remaining targets still run, so
/// every already-collected finding is still reported. A render error is surfaced here only when the
/// core passes reported none — the core budget lint already render-checks budgeted skill cells, so
/// this avoids double-reporting while still catching render failures in the kinds it does not
/// budget (subagents, instructions). A param-resolution failure is likewise left to that lint.
fn dry_run(
    project: &weaft_core::ir::Project,
    filter: &PluginFilter,
    existing: &[Diagnostic],
    profiles: &[&'static str],
) -> Vec<Diagnostic> {
    // Lint has no `--param`, so render with declared defaults (matches the core budget lint). A
    // failure here is already reported by that lint; swallow it rather than abort the whole report.
    if unit_params(project.units()[0], &[]).is_err() {
        return Vec::new();
    }
    let input = CompileInput {
        project,
        overrides: &[],
        explicit_target: false,
        filter,
    };

    let mut out = Vec::new();
    let mut render_reported = existing.iter().any(|d| d.rule() == &rules::WLT001);
    for target in project_targets(project) {
        match compile_target(&input, target) {
            Ok(compiled) => {
                let prepared = lint_embedded::TargetEvidence::new(project, &compiled, filter);
                let (merged, target_diags) = finish_target(compiled, filter);
                out.extend(
                    prepared
                        .findings(project, merged, profiles, existing)
                        .into_iter()
                        .filter(|finding| filter.keeps(finding)),
                );
                out.extend(
                    target_diags
                        .into_iter()
                        .filter(|d| !COMPILE_OWNED.contains(&d.rule())),
                );
            },
            // Collect at most one render error (the core budget lint owns precise per-cell
            // reporting); the point here is only to not let a render failure swallow the report.
            Err(e) => {
                if let Some(WeftError::SubagentRestriction { host, artifact, .. }) =
                    e.downcast_ref()
                {
                    out.push(
                        Diagnostic::error(&rules::WLC003, e.to_string())
                            .with_artifact(ArtifactKind::Subagent, artifact)
                            .with_host(*host),
                    );
                } else if !render_reported {
                    render_reported = true;
                    out.push(
                        Diagnostic::error(&rules::WLT001, format!("{e:#}"))
                            .with_help("check `host.*` references and `{% include %}` paths"),
                    );
                }
            },
        }
    }
    out
}
