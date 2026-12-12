//! `weaft preview` — render artifacts for one target and print to stdout (no files).

use super::build::{select_targets, validate_flat_params};
use super::package::{has_plugin_error, logical_duplicates};
use super::pipeline::{CompileInput, compile_target, finish_target, parse_overrides};
use super::plugin_filter::{PluginArgs, PluginFilter};
use super::report;
use std::path::Path;
use std::process::ExitCode;
use weaft_core::diag::WeftError;

#[derive(clap::Args)]
pub struct Args {
    /// Target to preview (default: the project's first supported target).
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

    // Default to the first selected target rather than every one.
    let target = *select_targets(&project, args.target.as_deref())?
        .first()
        .ok_or_else(|| WeftError::unknown_target("<none supported>"))?;

    if project.is_collection() {
        let dup_diags = logical_duplicates(&project);
        if !dup_diags.is_empty() {
            let mut diags = project.warnings.clone();
            diags.extend(dup_diags);
            report(&diags);
            return Ok(ExitCode::FAILURE);
        }
    }

    // Same merge + hard-byte path as `build`, so preview shows exactly the files build writes.
    let input = CompileInput {
        project: &project,
        overrides: &overrides,
        explicit_target: args.target.is_some(),
        filter: &filter,
    };
    let compiled = compile_target(&input, target)?;
    let (merged, target_diags) = finish_target(compiled, &filter);
    let withhold = project.is_collection() && has_plugin_error(&target_diags);
    let mut diags = project.warnings.clone();
    diags.extend(target_diags);
    let tally = report(&diags);

    if !withhold {
        println!(
            "# preview: {} ({})\n",
            target.capabilities().display_name,
            target.id()
        );
        for (relative, file) in merged {
            println!("# === {} ===", relative.display());
            println!("{}\n", String::from_utf8_lossy(&file.contents));
        }
    }

    Ok(if tally.has_errors() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
