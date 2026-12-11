//! Lint pipeline independent of CLI parsing and output.

use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::cli::Args;
use crate::context::Context;
use crate::discovery::{FileKind, infer_hosts};
use crate::finding::{Finding, Severity};
use crate::{frontmatter, rules, walk};

/// Settings for one invocation.
pub struct Options {
    /// Explicit input paths, resolved from the caller's working directory.
    pub paths: Vec<PathBuf>,
    /// Optional scan-root override.
    pub root: Option<PathBuf>,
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
    let mut files = walk::collect(&root, &cwd, &opts.paths)?;
    for file in &mut files {
        if file.kind != FileKind::Prompt {
            file.frontmatter = frontmatter::parse(&file.contents);
        }
    }
    let hosts = infer_hosts(&files);

    Ok(Context {
        root,
        hosts,
        profiles: BTreeSet::new(),
        files,
    })
}

/// Discover files and run lint rules.
pub fn execute(opts: &Options, cwd: &Path) -> Result<Outcome, ToolError> {
    let context = build_context(opts, cwd)?;
    if context.files.is_empty() && !opts.allow_empty {
        return Err(ToolError::new(format!(
            "no files found under {} (use --allow-empty to allow an empty scan)",
            context.root.display()
        )));
    }

    let mut findings = rules::run(&context);
    if opts.strict {
        escalate_warnings(&mut findings);
    }
    sort_findings(&mut findings);

    Ok(Outcome {
        findings,
        files_checked: context
            .files
            .into_iter()
            .map(|file| (file.rel, file.kind))
            .collect(),
        skipped: Vec::new(),
    })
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
