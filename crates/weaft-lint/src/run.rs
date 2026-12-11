//! Discovery pipeline independent of CLI parsing and output.

use std::collections::BTreeSet;
use std::convert::Infallible;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::cli::Args;
use crate::context::Context;
use crate::discovery::{FileKind, infer_hosts};
use crate::walk;

/// Settings for one invocation.
pub struct Options {
    /// Explicit input paths, resolved from the caller's working directory.
    pub paths: Vec<PathBuf>,
    /// Optional scan-root override.
    pub root: Option<PathBuf>,
    /// Whether an empty inventory is accepted.
    pub allow_empty: bool,
    /// Whether warnings escalate to errors.
    #[expect(dead_code, reason = "warning severity and --strict take effect in U16")]
    pub strict: bool,
}

impl From<Args> for Options {
    fn from(args: Args) -> Self {
        Self {
            paths: args.paths,
            root: args.root,
            allow_empty: args.allow_empty,
            strict: args.strict,
        }
    }
}

/// Inventory and findings available to the output layer.
pub struct Outcome {
    /// Rule findings, empty until rules land in U16.
    #[cfg_attr(not(test), expect(dead_code, reason = "finding output lands in U16"))]
    pub findings: Vec<Infallible>,
    /// Checked root-relative paths and their kinds.
    pub files_checked: Vec<(String, FileKind)>,
    /// Unsupported inputs reported by modes that track skipped paths.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "skip output lands in a later unit")
    )]
    pub skipped: Vec<(String, &'static str)>,
}

/// Failure that makes a run invalid and exits with code 2.
#[derive(Debug)]
pub struct ToolError {
    /// Diagnostic shown to the caller.
    pub message: String,
}

impl ToolError {
    /// Make a diagnostic for a failed run.
    pub fn new(message: String) -> Self {
        Self { message }
    }

    /// Preserve the path and the original I/O diagnostic.
    pub fn io(action: &str, path: &Path, error: &io::Error) -> Self {
        Self::new(format!("cannot {action} {}: {error}", path.display()))
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ToolError {}

/// Discover and read files, and infer hosts from their primary entries.
pub(crate) fn build_context(opts: &Options, cwd: &Path) -> Result<Context, ToolError> {
    let cwd = std::path::absolute(cwd)
        .map_err(|error| ToolError::io("resolve working directory", cwd, &error))?;
    let cwd = walk::normalize_input(&cwd)?;
    let root = walk::resolve_root(&cwd, opts.root.as_deref())?;
    let files = walk::collect(&root, &cwd, &opts.paths)?;
    let hosts = infer_hosts(&files);

    Ok(Context {
        root,
        hosts,
        profiles: BTreeSet::new(),
        files,
    })
}

/// Run discovery and produce the inventory for reporting.
pub fn execute(opts: &Options, cwd: &Path) -> Result<Outcome, ToolError> {
    let context = build_context(opts, cwd)?;
    if context.files.is_empty() && !opts.allow_empty {
        return Err(ToolError::new(format!(
            "no files found under {} (use --allow-empty to allow an empty scan)",
            context.root.display()
        )));
    }

    Ok(Outcome {
        findings: Vec::new(),
        files_checked: context
            .files
            .into_iter()
            .map(|file| (file.rel, file.kind))
            .collect(),
        skipped: Vec::new(),
    })
}
