//! Files and host selections shared by lint rules.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::config::Config;
use crate::discovery::{Discovery, Entry, entry_reads_path};
use crate::error::ToolError;
use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::frontmatter::Frontmatter;
use crate::hosts::resolve_host;

/// Evidence available for a planned asset. Its presence is distinct from readable text.
pub struct AssetEvidence {
    pub contents: Option<String>,
    pub executable: Option<bool>,
}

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
    pub pending_fallbacks: BTreeMap<String, PendingFallback>,
}

/// An ordinary discovery error which may belong to a configured Codex fallback.
pub(crate) struct PendingFallback {
    pub error: ToolError,
    pub claimed_by_codex: Cell<bool>,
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
    pub(crate) virtual_paths: BTreeSet<String>,
    pub(crate) virtual_assets: Option<BTreeMap<String, AssetEvidence>>,
    pub(crate) skipped: Vec<(String, &'static str)>,
    pub(crate) compiler_marketplace: Option<String>,
    pub(crate) compiler_plugins: BTreeMap<String, Option<bool>>,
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

impl Discovery {
    pub(crate) fn native_alternate_kind(&self, host: &str, file: &CheckedFile) -> Option<FileKind> {
        self.additional_target_layouts(&file.rel, file.kind)
            .find_map(|(reader, kind)| (reader == host).then_some(kind))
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
