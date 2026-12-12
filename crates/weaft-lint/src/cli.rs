//! Command-line arguments for the standalone linter.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::{Parser, ValueEnum};

/// Output formats available through the command line.
#[derive(Clone, Copy, ValueEnum)]
pub enum Format {
    Text,
    Json,
    Github,
}

/// Discover and check host-native coding-agent files.
#[derive(Parser)]
#[command(
    name = "weaft-lint",
    version = concat!(
        env!("CARGO_PKG_VERSION"),
        " (preview: every contract may change before the first crates.io release)"
    )
)]
pub struct Args {
    /// Files or directories to check. With no paths, scan the repository.
    pub paths: Vec<PathBuf>,

    /// Check a compiler output directory using the selected host's emit layout.
    #[arg(long, value_names = ["HOST", "DIR"], num_args = 2, action = clap::ArgAction::Set, conflicts_with = "paths")]
    pub emitted: Option<Vec<OsString>>,

    /// Attribute findings using an explicit compiler sidecar (unstable).
    #[arg(long, value_name = "FILE", requires = "emitted")]
    pub sourcemap: Option<PathBuf>,

    /// Override the detected repository root.
    #[arg(long, value_name = "DIR")]
    pub root: Option<PathBuf>,

    /// Enable a lint profile (portable). May be repeated.
    #[arg(long = "profile", value_name = "ID")]
    pub profiles: Vec<String>,

    /// Succeed when the scan finds no files.
    #[arg(long)]
    pub allow_empty: bool,

    /// Treat applicable warnings as errors.
    #[arg(long)]
    pub strict: bool,

    /// Format for findings and the scan summary.
    #[arg(long, value_enum, default_value = "text")]
    pub format: Format,
}
