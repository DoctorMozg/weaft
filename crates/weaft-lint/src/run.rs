//! Lint pipeline independent of CLI parsing and output.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::cli::Args;
use crate::context::Context;
use crate::error::ToolError;
use crate::file_kind::{FileKind, codex_doc_kind};
use crate::finding::{Finding, Severity};
use crate::hosts::resolve_host;
use crate::hosts::rules::{Level, WLB004, WLX005};
use crate::inventory::{Inventory, discover, native_hosts, resolve_file_failures};
use crate::{config, frontmatter, paths, rules, sourcemap, walk};

/// Settings for one invocation.
pub struct Options {
    /// Explicit input paths, resolved from the caller's working directory.
    pub paths: Vec<PathBuf>,
    /// Optional scan-root override.
    pub root: Option<PathBuf>,
    /// Profile IDs requested on the command line.
    pub profiles: Vec<String>,
    /// Whether an empty inventory is accepted.
    pub allow_empty: bool,
    /// Whether warnings escalate to errors.
    pub strict: bool,
}

impl From<Args> for Options {
    fn from(args: Args) -> Self {
        Self {
            paths: args.paths,
            root: args.root,
            profiles: args.profiles,
            allow_empty: args.allow_empty,
            strict: args.strict,
        }
    }
}

/// Inventory and findings available to the output layer.
pub struct Outcome {
    /// Findings sorted by path, line, column and rule code.
    pub findings: Vec<Finding>,
    /// Checked root-relative paths and their kinds.
    pub files_checked: Vec<(String, FileKind)>,
    /// Unsupported inputs reported by modes that track skipped paths.
    pub skipped: Vec<(String, &'static str)>,
    /// Sidecar status and stale count for a completed emitted scan.
    pub sourcemap: Option<sourcemap::Summary>,
}

/// Load configuration, discover files and determine the effective host selection.
pub(crate) fn build_context(opts: &Options, cwd: &Path) -> Result<Context, ToolError> {
    build_context_for(opts, cwd, None)
}

/// Prepare the same rule context for native and emitted inventory.
fn build_context_for(
    opts: &Options,
    cwd: &Path,
    selection: Option<(&'static str, &Path)>,
) -> Result<Context, ToolError> {
    let cli_profiles = config::resolve_profiles(&opts.profiles, "--profile")?;
    let cwd = std::path::absolute(cwd)
        .map_err(|error| ToolError::io("resolve working directory", cwd, &error))?;
    let cwd = walk::normalize_input(&cwd)?;
    let config_root = walk::resolve_root(&cwd, opts.root.as_deref())?;
    let (config, config_notices) = config::load(&config_root)?;
    let Inventory {
        root,
        collection:
            walk::Collection {
                mut files,
                failures,
                skipped,
                discovery,
            },
        emitted,
    } = match discover(selection, config_root, &cwd, &opts.paths, &config) {
        Ok(inventory) => inventory,
        Err(error) => return Err(with_notices(error, config_notices)),
    };
    let hosts = selection.map_or_else(
        || native_hosts(&config, &files, &failures, &discovery),
        |(host, _)| BTreeSet::from([host]),
    );
    let unreadable_candidates = match resolve_file_failures(failures, &hosts) {
        Ok(candidates) => candidates,
        Err(error) => return Err(with_notices(error, config_notices)),
    };
    for file in &mut files {
        if !file.kind.is_json() || file.reported_kind == FileKind::Prompt {
            file.frontmatter = frontmatter::parse(&file.contents);
        }
    }
    let profiles = config
        .profiles
        .iter()
        .copied()
        .chain(cli_profiles)
        .collect();
    let mut config_notices = config_notices;
    config_notices.extend(config.profile_notices(&profiles));

    Ok(Context {
        cwd,
        root,
        hosts,
        profiles,
        files,
        unreadable_candidates,
        discovery,
        skipped,
        virtual_paths: BTreeSet::new(),
        virtual_assets: None,
        compiler_plugins: BTreeMap::new(),
        compiler_marketplace: None,
        emitted,
        config,
        config_notices,
    })
}

/// Add the configuration notices that precede an invocation failure.
fn with_notices(mut error: ToolError, notices: Vec<Finding>) -> ToolError {
    error.notices.extend(notices);
    sort_findings(&mut error.notices);
    error
}

/// Discover files and run lint rules.
pub fn execute(opts: &Options, cwd: &Path) -> Result<Outcome, ToolError> {
    execute_context(opts, build_context(opts, cwd)?, None)
}

/// Check one host's compiled output using the configuration of the invoking repository.
pub fn execute_emitted(
    opts: &Options,
    cwd: &Path,
    host: &OsStr,
    directory: &Path,
    sidecar: Option<&Path>,
) -> Result<Outcome, ToolError> {
    let host_id = host
        .to_str()
        .and_then(resolve_host)
        .ok_or_else(|| ToolError::new(format!("unknown or unavailable emitted host {host:?}")))?;
    let sidecar = sidecar.map(|path| cwd.join(path));
    execute_context(
        opts,
        build_context_for(opts, cwd, Some((host_id, directory)))?,
        sidecar.as_deref(),
    )
}

/// Apply the same rule, sorting and severity pipeline to either inventory.
fn execute_context(
    opts: &Options,
    mut context: Context,
    sidecar: Option<&Path>,
) -> Result<Outcome, ToolError> {
    let (mut findings, chain_files) = rules::run(&context, &context.cwd, &opts.paths);
    for pending in
        std::mem::take(&mut context.unreadable_candidates.pending_fallbacks).into_values()
    {
        if !pending.claimed_by_codex.get() {
            return Err(with_notices(pending.error, context.config_notices));
        }
    }
    // An endpoint can be checked even when no native file made it into inventory.
    let checked_chain = findings
        .iter()
        .any(|finding| finding.rule() == &WLB004 || finding.rule() == &WLX005);
    warn_on_new_layouts(&context, &mut findings);
    apply_config(&context, &mut findings);

    let emitted = context.emitted.is_some();
    let skipped = context
        .emitted
        .map_or(context.skipped, |scope| scope.skipped);
    if context.files.is_empty()
        && skipped.is_empty()
        && context.unreadable_candidates.paths.is_empty()
        && chain_files.is_empty()
        && !checked_chain
        && !opts.allow_empty
    {
        findings.extend(context.config_notices);
        sort_findings(&mut findings);
        return Err(ToolError {
            message: format!(
                "no files found under {} (use --allow-empty to allow an empty scan)",
                context.root.display()
            ),
            notices: findings,
        });
    }
    let sourcemap = emitted.then(|| sourcemap::attach(&context.root, sidecar, &mut findings));
    findings.extend(context.config_notices);
    if opts.strict {
        escalate_warnings(&mut findings);
    }
    sort_findings(&mut findings);

    let mut files_checked: BTreeMap<_, _> = context
        .files
        .into_iter()
        .map(|file| (file.rel, file.reported_kind))
        .collect();
    for path in chain_files {
        let kind = if emitted {
            codex_doc_kind(Path::new(&path)).unwrap_or(FileKind::Prompt)
        } else {
            FileKind::Prompt
        };
        files_checked.entry(path).or_insert(kind);
    }
    Ok(Outcome {
        findings,
        files_checked: files_checked.into_iter().collect(),
        skipped,
        sourcemap,
    })
}

/// Existing error defaults stay advisory for newly discovered layouts until reviewed.
fn warn_on_new_layouts(context: &Context, findings: &mut [Finding]) {
    for finding in findings {
        if finding.severity == Severity::Error
            && context
                .discovery
                .classify(&finding.path)
                .is_some_and(|found| found.automatic)
        {
            finding.severity = Severity::Warning;
        }
    }
}

/// Apply rule levels before checking root-relative ignore prefixes.
fn apply_config(context: &Context, findings: &mut Vec<Finding>) {
    findings.retain_mut(|finding| {
        let rule = finding.rule();
        match context.config.levels.level_for(rule) {
            Some(Level::Off) => return false,
            Some(Level::Warn) => finding.severity = Severity::Warning,
            Some(Level::Error) => finding.severity = Severity::Error,
            None => {},
        }
        !context.config.ignores.iter().any(|(prefix, set)| {
            paths::path_prefix_matches(&finding.path, prefix) && set.contains(rule)
        })
    });
}

/// Apply strict mode according to each rule's escalation policy.
fn escalate_warnings(findings: &mut [Finding]) {
    for finding in findings {
        if finding.severity == Severity::Warning && finding.rule().escalates() {
            finding.severity = Severity::Error;
        }
    }
}

/// Keep all output formats in one deterministic order.
fn sort_findings(findings: &mut [Finding]) {
    let key = |finding: &Finding| (finding.line, finding.column, finding.rule().code());
    findings.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| key(left).cmp(&key(right)))
    });
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
