//! Lint pipeline independent of CLI parsing and output.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::cli::Args;
use crate::context::{Context, PendingFallback, UnreadableCandidates, entry_reads, is_codex_doc};
use crate::discovery::{FileKind, infer_hosts};
use crate::finding::{Finding, Severity};
use crate::hosts::resolve_host;
use crate::hosts::rules::{Level, WLB004, WLX005};
use crate::{config, frontmatter, rules, walk};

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
}

/// Failure that makes a run invalid and exits with code 2.
pub struct ToolError {
    /// Diagnostic shown to the caller.
    pub message: String,
    /// Notices collected before the scan failed.
    pub notices: Vec<Finding>,
}

impl ToolError {
    /// Make a diagnostic for a failed run.
    pub fn new(message: String) -> Self {
        Self {
            message,
            notices: Vec::new(),
        }
    }

    /// Preserve the path and the original I/O diagnostic.
    pub fn io(action: &str, path: &Path, error: &io::Error) -> Self {
        Self::new(format!("cannot {action} {}: {error}", path.display()))
    }
}

impl fmt::Debug for ToolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ToolError")
            .field("message", &self.message)
            .field("notice_count", &self.notices.len())
            .finish()
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ToolError {}

/// Load configuration, discover files and determine the effective host selection.
pub(crate) fn build_context(opts: &Options, cwd: &Path) -> Result<Context, ToolError> {
    let cli_profiles = config::resolve_profiles(&opts.profiles, "--profile")?;
    let cwd = std::path::absolute(cwd)
        .map_err(|error| ToolError::io("resolve working directory", cwd, &error))?;
    let cwd = walk::normalize_input(&cwd)?;
    let root = walk::resolve_root(&cwd, opts.root.as_deref())?;
    let (config, config_notices) = config::load(&root)?;
    let walk::Collection {
        mut files,
        failures,
    } = match walk::collect(&root, &cwd, &opts.paths, &config.exclude) {
        Ok(collection) => collection,
        Err(error) => return Err(with_notices(error, config_notices)),
    };
    let hosts = config.hosts.as_ref().map_or_else(
        || {
            let mut inferred = infer_hosts(&files);
            inferred.extend(
                failures
                    .iter()
                    .filter(|failure| failure.regular)
                    .filter_map(|failure| resolve_host(failure.entry?.primary?)),
            );
            inferred
        },
        |ids| ids.iter().copied().collect(),
    );
    let unreadable_candidates = match resolve_file_failures(failures, &hosts) {
        Ok(candidates) => candidates,
        Err(error) => return Err(with_notices(error, config_notices)),
    };
    for file in &mut files {
        if file.kind != FileKind::Prompt {
            file.frontmatter = frontmatter::parse(&file.contents);
        }
    }
    let profiles = config
        .profiles
        .iter()
        .copied()
        .chain(cli_profiles)
        .collect();

    Ok(Context {
        cwd,
        root,
        hosts,
        profiles,
        files,
        unreadable_candidates,
        config,
        config_notices,
    })
}

/// Give the ordered Codex loader responsibility only when no other selected host reads the file.
fn resolve_file_failures(
    failures: Vec<walk::FileFailure>,
    hosts: &BTreeSet<&str>,
) -> Result<UnreadableCandidates, ToolError> {
    let mut unreadable = UnreadableCandidates::default();
    for failure in failures {
        if !hosts.contains("codex")
            || failure.entry.is_some_and(|entry| {
                hosts
                    .iter()
                    .any(|host| *host != "codex" && entry_reads(host, entry))
            })
        {
            return Err(failure.error);
        }
        if !is_codex_doc(&failure.abs) {
            unreadable.pending_fallbacks.insert(
                failure.rel,
                PendingFallback {
                    error: failure.error,
                    claimed_by_codex: Cell::new(false),
                },
            );
        }
        if failure.regular {
            unreadable.paths.push(failure.abs);
        }
    }
    Ok(unreadable)
}

/// Add the configuration notices that precede an invocation failure.
fn with_notices(mut error: ToolError, notices: Vec<Finding>) -> ToolError {
    error.notices.extend(notices);
    sort_findings(&mut error.notices);
    error
}

/// Discover files and run lint rules.
pub fn execute(opts: &Options, cwd: &Path) -> Result<Outcome, ToolError> {
    let mut context = build_context(opts, cwd)?;
    let (mut findings, fallbacks) = rules::run(&context, &context.cwd, &opts.paths);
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
    apply_config(&context, &mut findings);
    findings.extend(context.config_notices);

    if context.files.is_empty()
        && context.unreadable_candidates.paths.is_empty()
        && fallbacks.is_empty()
        && !checked_chain
        && !opts.allow_empty
    {
        sort_findings(&mut findings);
        return Err(ToolError {
            message: format!(
                "no files found under {} (use --allow-empty to allow an empty scan)",
                context.root.display()
            ),
            notices: findings,
        });
    }
    if opts.strict {
        escalate_warnings(&mut findings);
    }
    sort_findings(&mut findings);

    let mut files_checked: BTreeMap<_, _> = context
        .files
        .into_iter()
        .map(|file| (file.rel, file.kind))
        .collect();
    for path in fallbacks {
        files_checked.entry(path).or_insert(FileKind::Prompt);
    }
    Ok(Outcome {
        findings,
        files_checked: files_checked.into_iter().collect(),
        skipped: Vec::new(),
    })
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
            config::path_prefix_matches(&finding.path, prefix) && set.contains(rule)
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
mod tests {
    use crate::finding::{Finding, Severity};
    use crate::hosts::rules::{WLF003, WLS004};

    use super::{escalate_warnings, sort_findings};

    #[test]
    fn strict_leaves_non_escalating_config_notices_at_warning() {
        let mut findings = [
            Finding::new(&WLS004, Severity::Warning, "example.md", "invalid YAML"),
            Finding::new(
                &WLF003,
                Severity::Warning,
                "weaft-lint.toml",
                "config notice",
            ),
        ];

        escalate_warnings(&mut findings);

        assert!(matches!(findings[0].severity, Severity::Error));
        assert!(matches!(findings[1].severity, Severity::Warning));
    }

    #[test]
    fn findings_sort_by_path_then_line_then_column_then_rule_code() {
        let finding = |rule, path, line, column| {
            let mut finding = Finding::new(rule, Severity::Warning, path, "warning");
            finding.line = Some(line);
            finding.column = Some(column);
            finding
        };
        let mut findings = [
            finding(&WLF003, "z.md", 1, 1),
            finding(&WLF003, "a.md", 8, 1),
            finding(&WLS004, "a.md", 7, 2),
            finding(&WLF003, "a.md", 7, 2),
            finding(&WLS004, "a.md", 7, 1),
        ];

        sort_findings(&mut findings);

        assert_eq!(
            findings.each_ref().map(|finding| (
                finding.path.as_str(),
                finding.line,
                finding.column,
                finding.rule().code(),
            )),
            [
                ("a.md", Some(7), Some(1), "WLS004"),
                ("a.md", Some(7), Some(2), "WLF003"),
                ("a.md", Some(7), Some(2), "WLS004"),
                ("a.md", Some(8), Some(1), "WLF003"),
                ("z.md", Some(1), Some(1), "WLF003"),
            ],
        );
    }
}
