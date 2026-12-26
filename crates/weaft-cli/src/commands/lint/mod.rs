//! `weaft lint` — run all lint passes and report findings.
//!
//! Besides the core passes, `lint` dry-runs the build through the same [`finish_target`] path as
//! `weaft build`: the hard-byte cap (ADR-0005, e.g. codex's 32 KiB `AGENTS.md`) needs the merged
//! bytes core lint cannot see, so `lint` and `build` share one code path to agree on it.

mod embedded;

use self::embedded::{AuthoredEvidence, TargetEvidence};
use crate::compile::driver::compile_lint_target;
use crate::compile::finish::{COMPILE_OWNED, finish_target};
use crate::compile::input::CompileInput;
use crate::compile::logical_duplicates::logical_duplicates;
use crate::compile::plugin_filter::{PluginArgs, PluginFilter};
use crate::compile::preselect::parse_overrides;
use crate::compile::unread_routes::unread_routes;
use crate::console::errln;
use crate::diagnostics::report;
use crate::target_selection::{TargetLookup, project_targets};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;
use weaft_core::companions::SourceDiscovery;
use weaft_core::diag::Diagnostic;
use weaft_core::lint;
use weaft_hosts::rules;
use weaft_targets::{Target, target_for_host};

#[derive(clap::Args)]
pub struct Args {
    /// Treat token-budget overflows and skill-layout warnings as errors (otherwise warnings).
    #[arg(long)]
    pub strict: bool,
    /// Treat WLC019 guard-loss findings as errors, ignoring lint rule levels and allowances.
    #[arg(long)]
    pub strict_migration: bool,
    /// Override a declared parameter, repeatable: `--param key=value`.
    #[arg(long = "param", value_name = "KEY=VALUE")]
    pub params: Vec<String>,
    #[command(flatten)]
    pub plugins: PluginArgs,
}

pub fn run(manifest: &Path, args: &Args) -> miette::Result<ExitCode> {
    run_with_targets(manifest, args, target_for_host).map(|(exit, _)| exit)
}

pub(super) fn run_with_targets(
    manifest: &Path,
    args: &Args,
    lookup: TargetLookup,
) -> miette::Result<(ExitCode, Vec<Diagnostic>)> {
    let mut authored = AuthoredEvidence::default();
    let project = weaft_core::parse::load_project_observing(manifest, &mut |artifact, text| {
        authored.observe(artifact, text);
    })?;
    let filter = PluginFilter::from_names(&project, args.plugins.names())?;
    let overrides = parse_overrides(&args.params)?;

    let sources = SourceDiscovery::new(&project);
    let targets = project_targets(&project, lookup);
    let mut diags = lint::collect_with_params(lint::LintRequest {
        project: &project,
        strict: args.strict,
        include: &|p| filter.includes(p),
        sources: &sources,
        host_view: &|host| lookup(host).map_or(host, Target::capabilities),
        overrides: &overrides,
    });
    let profiles = lint::profiles(&project);
    if project.is_collection() {
        diags.extend(logical_duplicates(&project, &targets, &overrides));
    }
    diags.extend(unread_routes(&project, &filter, &overrides));
    let mut input = CompileInput::with_sources(&project, &overrides, false, &filter, sources);
    input.strict_migration = args.strict_migration;
    let mut dry = dry_run(&input, &mut diags, &profiles, &targets);
    dry.extend(authored.findings(&project, &filter, &profiles));

    lint::apply_config(&project, &mut diags);
    if args.strict_migration {
        let (strict_guards, mut rest): (Vec<_>, Vec<_>) =
            dry.into_iter().partition(|d| d.rule() == &rules::WLC019);
        lint::apply_config_rules(&project, &mut rest);
        rest.extend(strict_guards);
        dry = rest;
    } else {
        lint::apply_config_rules(&project, &mut dry);
    }
    diags.extend(dry);
    lint::drop_guarded_advisories(&mut diags);

    let tally = report(&diags);
    if diags.is_empty() {
        errln!("no issues found");
    } else {
        errln!("{} error(s), {} warning(s)", tally.errors, tally.warnings);
    }

    let exit = if tally.has_errors() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    };
    Ok((exit, diags))
}

/// Drive the build pipeline's finish stage for every target the project compiles for, returning
/// non-core diagnostics (such as the hard-byte cap) without writing any files.
///
/// This reuses [`compile_lint_target`] and [`finish_target`], so the hard-byte cap applies to
/// `lint` exactly when it applies to `build`. Rules in [`COMPILE_OWNED`] are dropped here because
/// the core `targets` lint already emits them.
///
/// Render errors collected here supplement the core budget checks without hiding other files.
fn dry_run(
    input: &CompileInput<'_>,
    existing: &mut [Diagnostic],
    profiles: &[&'static str],
    targets: &[&dyn Target],
) -> Vec<Diagnostic> {
    let (project, filter) = (input.project, input.filter);
    // Core lint reports parameter errors; the lint compile skips each failing unit and keeps
    // the diagnostics of the others.
    let mut out = Vec::new();
    let mut rendered_paths = BTreeSet::new();
    for &target in targets {
        let target_diags = match compile_lint_target(input, target) {
            Ok(mut compiled) => {
                let prepared = TargetEvidence::new(project, &mut compiled, filter);
                let (merged, target_diags) = finish_target(compiled, filter);
                out.extend(
                    prepared
                        .findings(project, &merged, profiles, existing)
                        .into_iter()
                        .filter(|finding| filter.keeps(finding)),
                );
                target_diags
            },
            // The findings retained before the failure still report (ADR-0031 D4).
            Err(failure) => {
                let error = Diagnostic::error(&rules::WLT001, format!("{:#}", failure.error))
                    .with_host(target.id())
                    .with_help("check `host.*` references and `{% include %}` paths");
                failure.diags.into_iter().chain([error]).collect()
            },
        };
        out.extend(target_diags.into_iter().filter(|d| {
            !COMPILE_OWNED.contains(&d.rule())
                && !reported_by_core(d, existing)
                && keep_render_error(d, existing, &mut rendered_paths)
        }));
    }
    out
}

/// Core lint already selects overrides and looks up mapped values with the run's parameters,
/// so drop the dry-run copy of the same source, rule, host and field.
fn reported_by_core(diag: &Diagnostic, existing: &[Diagnostic]) -> bool {
    let same = |other: &Diagnostic| {
        other.rule() == diag.rule()
            && other.host == diag.host
            && other.plugin == diag.plugin
            && other.location == diag.location
            && other.message == diag.message
            && other
                .artifact
                .as_ref()
                .zip(diag.artifact.as_ref())
                .is_some_and(|(a, b)| a.kind == b.kind && a.name == b.name)
    };
    [&rules::WLC016, &rules::WLC017].contains(&diag.rule()) && existing.iter().any(same)
}

/// One render error per host, source and recipient: a shared source rendered for two plugins
/// fails once for each of them.
fn keep_render_error(
    diag: &Diagnostic,
    existing: &mut [Diagnostic],
    paths: &mut BTreeSet<(String, String, Option<String>)>,
) -> bool {
    if diag.rule() != &rules::WLT001 {
        return true;
    }
    if let (Some(host), Some(path)) = (&diag.host, &diag.location) {
        return !existing.iter().any(|d| {
            d.rule() == diag.rule()
                && d.host == diag.host
                && d.location == diag.location
                && d.plugin == diag.plugin
        }) && paths.insert((host.clone(), path.clone(), diag.plugin.clone()));
    }
    let matching = existing.iter_mut().find(|other| {
        other.rule() == &rules::WLT001
            && other.host == diag.host
            && other.plugin == diag.plugin
            && other
                .artifact
                .as_ref()
                .zip(diag.artifact.as_ref())
                .is_some_and(|(a, b)| a.kind == b.kind && a.name == b.name)
    });
    if let Some(other) = matching {
        other.message.clone_from(&diag.message);
        false
    } else {
        true
    }
}
