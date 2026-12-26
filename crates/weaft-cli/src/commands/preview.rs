//! `weaft preview` — render artifacts for one target and print to stdout (no files).

use crate::compile::driver::compile_target;
use crate::compile::finish::finish_target;
use crate::compile::input::CompileInput;
use crate::compile::load;
use crate::compile::merge::{Member, MemberKind};
use crate::compile::plugin_filter::{PluginArgs, PluginFilter};
use crate::compile::preselect::parse_overrides;
use crate::compile::withhold::withholds_target;
use crate::console::outln;
use crate::diagnostics::{report, report_param_errors};
use crate::paths::filesystem_member_path;
use crate::preflight::{report_logical_duplicates, validate_flat_compile_params};
use crate::target_selection::{TargetLookup, select_targets};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use weaft_core::diag::WeftError;
use weaft_hosts::sourcemap::SourceMapOmitted;

#[derive(clap::Args)]
pub struct Args {
    /// Target to preview (default: the project's first supported target).
    #[arg(long)]
    pub target: Option<String>,
    /// Override a declared parameter, repeatable: `--param key=value`.
    #[arg(long = "param", value_name = "KEY=VALUE")]
    pub params: Vec<String>,
    /// Treat WLC019 guard-loss findings as errors and withhold affected output.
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
    let project = load(manifest)?;
    let filter = PluginFilter::from_names(&project, args.plugins.names())?;
    let overrides = parse_overrides(&args.params)?;

    // Default to the first selected target rather than every one.
    let targets = select_targets(&project, args.target.as_deref(), lookup);
    let mut input = CompileInput::new(&project, &overrides, args.target.is_some(), &filter);
    input.strict_migration = args.strict_migration;
    validate_flat_compile_params(&mut input, targets.iter().flatten().copied().take(1))?;
    let target = *targets?
        .first()
        .ok_or_else(|| WeftError::unknown_target("<none supported>"))?;

    // Same merge + hard-byte path as `build`, so preview shows exactly the files build writes.
    if report_logical_duplicates(&input, &[target]) {
        return Ok(ExitCode::FAILURE);
    }

    let mut compiled = match compile_target(&input, target) {
        Ok(compiled) => compiled,
        Err(failure) => {
            let mut diags = project.warnings.clone();
            diags.extend(failure.diags);
            report(&diags);
            report_param_errors(&failure.param_errors);
            return Err(failure.error);
        },
    };
    let omitted = std::mem::take(&mut compiled.omitted);
    let (members, target_diags) = finish_target(compiled, &filter);
    let withhold = withholds_target(&target_diags);
    let mut diags = project.warnings.clone();
    diags.extend(target_diags);
    let tally = report(&diags);

    if !withhold {
        outln!(
            "# preview: {} ({})\n",
            target.capabilities().display_name,
            target.id()
        );
        print_sections(&members, &omitted)?;
    }

    Ok(if tally.has_errors() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn print_sections(
    members: &BTreeMap<PathBuf, Member>,
    omitted: &[SourceMapOmitted],
) -> miette::Result<()> {
    enum Section<'a> {
        Emitted(&'a Member),
        Omitted(&'a str),
    }

    let mut sections: Vec<_> = members
        .iter()
        .map(|(path, member)| (filesystem_member_path(path), Section::Emitted(member)))
        .chain(
            omitted
                .iter()
                .map(|row| (row.path.clone(), Section::Omitted(&row.when))),
        )
        .collect();
    sections.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, section) in sections {
        match section {
            Section::Emitted(member) => {
                let bytes = member.bytes()?;
                if matches!(member.kind, MemberKind::Companion { icon: true, .. }) {
                    outln!("# === {path} ({} bytes) ===", bytes.len());
                } else {
                    match std::str::from_utf8(&bytes) {
                        Ok(text) if !text.contains('\0') => outln!("# === {path} ===\n{text}\n"),
                        _ => outln!("# === {path} (binary: {} bytes) ===", bytes.len()),
                    }
                }
            },
            Section::Omitted(when) => outln!("# === {path} (omitted: when {when} is false) ==="),
        }
    }
    Ok(())
}
