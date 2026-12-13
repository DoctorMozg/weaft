//! Files and host selections shared by lint rules.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::discovery::{Discovery, Entry, FileKind};
use crate::embedded::AssetEvidence;
use crate::emitted;
use crate::finding::Finding;
use crate::frontmatter::Frontmatter;
use crate::run::ToolError;

pub(crate) const CODEX_DOCS: [(&str, FileKind); 2] = [
    ("AGENTS.override.md", FileKind::AgentsOverride),
    ("AGENTS.md", FileKind::AgentsMd),
];

/// Match installed names without changing other hosts' discovery classifications.
pub(crate) fn codex_doc_kind(path: &Path) -> Option<FileKind> {
    let name = path.file_name()?;
    CODEX_DOCS
        .iter()
        .find_map(|(candidate, kind)| (name == *candidate).then_some(*kind))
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
    pub emitted: Option<emitted::Scope>,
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

pub(crate) fn entry_reads_path(host: &str, entry: &Entry, rel: &str) -> bool {
    entry_reads(host, entry)
        && !(host == "pi" && entry.kind == FileKind::AntigravityAgent && rel.ends_with(".chain.md"))
}

/// A primary and an additional documented reader both need independent read errors.
pub(crate) fn entry_reads(host: &str, entry: &Entry) -> bool {
    entry.primary == Some(host) || entry.readers.iter().any(|reader| reader.host == host)
}
