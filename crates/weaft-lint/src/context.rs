//! Files and host selections shared by lint rules.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::config::Config;
use crate::discovery::{Discovery, Entry, entry_reads_path};
use crate::error::ToolError;
use crate::evidence::Evidence;
use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::frontmatter::Frontmatter;
use crate::hosts::resolve_host;

/// Directories eligible for Codex chains and unsupported files to report.
#[derive(Default)]
pub struct EmittedScope {
    pub directories: Vec<PathBuf>,
    pub skipped: Vec<(String, &'static str)>,
}

/// Keep genuinely unreadable regular files in Codex scope without supplying placeholder text.
#[derive(Default)]
pub(crate) struct UnreadableCandidates {
    pub paths: Vec<PathBuf>,
    /// Discovery errors that a configured Codex fallback may claim, by root-relative path.
    pub pending_fallbacks: BTreeMap<String, ToolError>,
}

/// One installed file selected for checking.
pub struct CheckedFile {
    /// Root-relative path with slash separators.
    pub rel: String,
    /// Absolute installed path, including a symlink's own name.
    pub abs: PathBuf,
    /// Kind used for host-specific checks.
    pub kind: FileKind,
    /// Stable JSON inventory label, including explicit legacy prompts.
    pub reported_kind: FileKind,
    /// Discovery entry, absent for an explicitly named prompt.
    pub entry: Option<&'static Entry>,
    /// UTF-8 input supplied to the rule engine.
    pub contents: String,
    /// The parsed leading YAML block, if present.
    pub frontmatter: Option<Frontmatter>,
}

/// Inventory and selections for one invocation.
pub struct Context {
    /// Normalized working directory used to resolve input paths.
    pub cwd: PathBuf,
    /// Scan root, also the bound for emitted Codex chains.
    pub root: PathBuf,
    /// Selected host IDs.
    pub hosts: BTreeSet<&'static str>,
    /// Selected profile IDs.
    pub profiles: BTreeSet<&'static str>,
    pub(crate) discovery: Discovery,
    pub(crate) evidence: Evidence,
    pub(crate) skipped: Vec<(String, &'static str)>,
    /// Checked files in report order.
    pub files: Vec<CheckedFile>,
    /// I/O failures that need the Codex chain's candidate and budget decisions.
    pub unreadable_candidates: UnreadableCandidates,
    /// Extra inventory for scans using the compiler's output layout.
    pub emitted: Option<EmittedScope>,
    /// Configuration resolved from the invocation root.
    pub config: Config,
    /// Warnings emitted while resolving configuration.
    pub config_notices: Vec<Finding>,
}

impl Context {
    /// Whether the selected host reads this installed file.
    pub fn host_reads(&self, host: &str, file: &CheckedFile) -> bool {
        self.hosts.contains(host)
            && file
                .entry
                .is_some_and(|entry| entry_reads_path(host, entry, &file.rel))
    }
}

/// Infer selectable hosts from primary layouts only.
pub fn infer_hosts(files: &[CheckedFile]) -> BTreeSet<&'static str> {
    files
        .iter()
        .filter_map(|file| file.entry?.primary)
        .filter_map(resolve_host)
        .collect()
}
