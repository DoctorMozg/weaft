//! Import an inspected Claude package without executing or fetching its components.

mod inventory;
mod mapping;
mod native;
mod plan;
mod report;
mod selection;

use crate::console::{errln, outln};
use crate::output::containment;
use miette::{IntoDiagnostic, Result, WrapErr, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// Root of the local Claude plugin.
    source: PathBuf,
    /// New or empty weaft source directory.
    #[arg(long)]
    out: PathBuf,
    /// Local marketplace JSON used with --entry to select one plugin.
    #[arg(long, requires = "entry")]
    marketplace: Option<PathBuf>,
    /// Name of the explicit marketplace entry.
    #[arg(long, requires = "marketplace")]
    entry: Option<String>,
    /// Targets to include in the generated project, repeatable.
    #[arg(long = "target")]
    targets: Vec<String>,
    /// An additional exact plugin-relative data file to preserve, repeatable.
    #[arg(long = "include-file")]
    include_files: Vec<String>,
    /// Rewrite verified relocated skill links in the generated package README.
    #[arg(long)]
    rewrite_readme_links: bool,
    /// Explicit plugin-relative Codex hook file to use when targeting Codex.
    #[arg(long)]
    codex_hooks: Option<PathBuf>,
    /// Opt into the verified installed Codex package MCP mapping.
    #[arg(long)]
    codex_mcp: bool,
}

pub fn run(args: &Args) -> Result<ExitCode> {
    let source = source_dir(&args.source)?;
    let destination = destination_dir(&source, &args.out)?;
    let selected_marketplace = args
        .marketplace
        .as_ref()
        .zip(args.entry.as_deref())
        .map(|(path, entry)| selection::Marketplace { path, entry });
    let selected = selection::select(&source, selected_marketplace)?;
    let inventory = inventory::inventory(&source)?;
    let migration = plan::plan(&source, &selected, inventory, args)?;
    let parent = destination.parent().expect("validated output parent");
    let staging = tempfile::Builder::new()
        .prefix(".weaft-import-")
        .tempdir_in(parent)
        .into_diagnostic()
        .wrap_err("creating import staging directory")?;
    migration.write(staging.path())?;
    crate::compile::load(&staging.path().join("weaft.yaml"))
        .wrap_err("checking imported source")?;
    publish(&staging, &destination)?;
    outln!("{}", migration.report_json()?);
    errln!("imported Claude plugin → {}", destination.display());
    Ok(ExitCode::SUCCESS)
}

fn source_dir(path: &Path) -> Result<PathBuf> {
    let path = path.components().as_path();
    if !containment::lstat(path)?.is_some_and(|kind| kind.is_dir()) {
        bail!("source {} must be a real directory", path.display());
    }
    path.canonicalize()
        .into_diagnostic()
        .wrap_err("resolving the source directory")
}

fn destination_dir(source: &Path, requested: &Path) -> Result<PathBuf> {
    let Some(name) = requested.file_name() else {
        bail!("output {} must name a directory", requested.display());
    };
    let parent = requested
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent
        .canonicalize()
        .into_diagnostic()
        .wrap_err_with(|| format!("resolving output parent {}", parent.display()))?;
    let path = parent.join(name);
    if path.starts_with(source) || source.starts_with(&path) {
        bail!("output {} overlaps the source directory", path.display());
    }
    check_empty(&path)?;
    Ok(path)
}

fn check_empty(path: &Path) -> Result<()> {
    if let Some(kind) = containment::lstat(path)? {
        if !kind.is_dir() || fs::read_dir(path).into_diagnostic()?.next().is_some() {
            bail!(
                "output {} must be a new or empty real directory",
                path.display()
            );
        }
    }
    Ok(())
}

fn publish(staging: &tempfile::TempDir, destination: &Path) -> Result<()> {
    check_empty(destination)?;
    #[cfg(windows)]
    if destination.is_dir() {
        // Windows cannot rename a directory over an existing empty directory.
        fs::remove_dir(destination).into_diagnostic()?;
    }
    fs::rename(staging.path(), destination)
        .into_diagnostic()
        .wrap_err_with(|| format!("publishing imported source to {}", destination.display()))
}
