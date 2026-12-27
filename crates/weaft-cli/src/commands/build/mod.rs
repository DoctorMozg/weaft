//! `weaft build` — compile skills and subagents to host-specific files under `dist/`.

mod codex_manifests;
mod plan;
mod write;
mod zip;

use self::plan::{HostOutcome, HostResult, plan_host};
use self::write::write_plan;
use self::zip::build_zip;
use crate::compile::input::CompileInput;
use crate::compile::load;
use crate::compile::output::CompileFailure;
use crate::compile::plugin_filter::{PluginArgs, PluginFilter};
use crate::compile::preselect::parse_overrides;
use crate::console::errln;
use crate::diagnostics::{DiagTally, report, report_param_errors};
use crate::preflight::{report_logical_duplicates, validate_flat_compile_params};
use crate::target_selection::{TargetLookup, select_targets};
use miette::IntoDiagnostic;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use weaft_core::diag::Diagnostic;
use weaft_hosts::rules;
use weaft_targets::Target;

#[derive(clap::Args)]
pub struct Args {
    /// Build only this target id (default: every target the project supports).
    #[arg(long)]
    pub target: Option<String>,
    /// Output directory.
    #[arg(long, default_value = "dist")]
    pub out: PathBuf,
    /// Override a declared parameter, repeatable: `--param key=value`.
    #[arg(long = "param", value_name = "KEY=VALUE")]
    pub params: Vec<String>,
    /// Write source maps alongside host directories.
    #[arg(long)]
    pub sourcemap: bool,
    /// Write HOST.zip in the output directory.
    #[arg(long, requires = "target", conflicts_with = "sourcemap")]
    pub zip: bool,
    /// Treat WLC019 guard-loss findings as errors and withhold affected targets.
    #[arg(long)]
    pub strict_migration: bool,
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
    if args.sourcemap && !args.plugins.names().is_empty() {
        // ADR-0014 §4: a filtered build would overwrite the map with a partial one.
        return Err(miette::miette!(
            "`--sourcemap` cannot be combined with `--plugin`: a filtered build would replace \
             the source map with a partial one"
        ));
    }
    let project = load(manifest)?;
    if args.zip && !args.plugins.names().is_empty() && project.info.shared_resources.is_empty() {
        clap::Error::raw(
            clap::error::ErrorKind::ArgumentConflict,
            "the argument '--zip' cannot be used with '--plugin <NAME>'",
        )
        .print()
        .into_diagnostic()?;
        return Ok(ExitCode::from(2));
    }
    let filter = PluginFilter::from_names(&project, args.plugins.names())?;
    let overrides = parse_overrides(&args.params)?;
    let targets = select_targets(&project, args.target.as_deref(), lookup);
    let mut input = CompileInput::new(&project, &overrides, args.target.is_some(), &filter);
    input.strict_migration = args.strict_migration;
    validate_flat_compile_params(&mut input, targets.iter().flatten().copied())?;
    let targets = targets?;
    if report_logical_duplicates(&input, &targets) {
        return Ok(ExitCode::FAILURE);
    }

    let mut all_diags: Vec<Diagnostic> = project.warnings.clone();
    let mut total_files = 0usize;
    let mut inspection_failed = false;

    for target in &targets {
        if args.zip {
            return build_zip(&input, *target, &args.out);
        }
        total_files += build_directory_target(
            &input,
            *target,
            args,
            &mut all_diags,
            &mut inspection_failed,
        )?;
    }

    let tally = report_build_diagnostics(&mut all_diags);
    errln!(
        "built {total_files} file(s) for {} target(s) → {}",
        targets.len(),
        args.out.display()
    );

    Ok(if tally.has_errors() || inspection_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn report_build_diagnostics(diags: &mut Vec<Diagnostic>) -> DiagTally {
    // Each host pass already groups affected plugins by field. Repeated passes use the same input.
    let is_metadata = |diag: &Diagnostic| diag.rule() == &rules::WLP023;
    diags.sort_by(|a, b| {
        is_metadata(a).cmp(&is_metadata(b)).then_with(|| {
            if is_metadata(a) && is_metadata(b) {
                (&a.host, &a.message).cmp(&(&b.host, &b.message))
            } else {
                std::cmp::Ordering::Equal
            }
        })
    });
    diags.dedup_by(|a, b| {
        is_metadata(a) && is_metadata(b) && a.host == b.host && a.message == b.message
    });
    report(diags)
}

fn build_directory_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
    args: &Args,
    all_diags: &mut Vec<Diagnostic>,
    inspection_failed: &mut bool,
) -> miette::Result<usize> {
    let HostResult { diags, outcome } = match plan_host(input, target, &args.out) {
        Ok(result) => result,
        Err(failure) => return report_compile_failure(failure, all_diags).map(|()| 0),
    };
    all_diags.extend(diags);
    let plan = match outcome {
        HostOutcome::Ready(plan) => plan,
        HostOutcome::Withheld => return Ok(0),
        HostOutcome::InspectionFailed(errors) => {
            *inspection_failed = true;
            for error in errors {
                errln!("{error:?}");
            }
            return Ok(0);
        },
    };
    let written = plan
        .hooks
        .check(&args.out, target.id(), plan.members.keys())
        .and_then(|unsafe_output| match unsafe_output {
            Some(diag) => Ok(Some(diag)),
            None => write::inspect_declared_destinations(&plan, &args.out, target.id()),
        })
        .and_then(|unsafe_output| {
            if let Some(diag) = unsafe_output {
                all_diags.push(diag);
                Ok(0)
            } else {
                write_plan(plan, target.id(), &args.out, args.sourcemap)
            }
        });
    written.inspect_err(|_| {
        report_build_diagnostics(all_diags);
    })
}

/// When retained findings already withhold the host, print the compile error beside them and let
/// later hosts build; otherwise the error stops the build (ADR-0031 D4).
fn report_compile_failure(
    failure: CompileFailure,
    all_diags: &mut Vec<Diagnostic>,
) -> miette::Result<()> {
    let withholds = failure.withholds();
    all_diags.extend(failure.diags);
    if !withholds {
        report_build_diagnostics(all_diags);
    }
    report_param_errors(&failure.param_errors);
    if withholds {
        errln!("{:?}", failure.error);
        Ok(())
    } else {
        Err(failure.error)
    }
}
