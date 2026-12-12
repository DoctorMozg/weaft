//! Model the trusted Codex project instruction loader.

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::config::{CodexConfig, path_prefix_matches};
use crate::context::Context;
use crate::finding::{Finding, Severity};
use crate::hosts::rules::{WLB004, WLS005};
use crate::spec::{Basis, Example, RuleSpec};
use crate::walk;

const HOST: &str = "codex";
const CONFIG: &str = ".codex/config.toml";
const BUILTIN_NAMES: [&str; 2] = ["AGENTS.override.md", "AGENTS.md"];
const DEFAULT_CAP: usize = 32 * 1024;
const CODEX_SCAN: &str = "version = 1\nhosts = [\"codex\"]\n";
const CHAIN_HELP: &str = "Assumes a trusted project with project_root_markers = [\".git\"]. \
    The budget excludes global ~/.codex instructions and separators. \
    weaft build uses a fixed 32 KiB cap and may disagree.";

const CHAIN_SIZE: RuleSpec = RuleSpec {
    rule: &WLB004,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "The selected repo instruction chain loses bytes to Codex's cumulative project document cap.",
    hosts: &[HOST],
    source: "https://github.com/openai/codex/blob/ec29bc224d01685e84c0886f2aa2b204bfa5db63/codex-rs/core/src/agents_md.rs",
    checked_on: "2026-12-10",
    counterparts: &["WLB003"],
    pass: Example {
        files: &[("AGENTS.md", "keep"), (CONFIG, "project_doc_max_bytes = 4")],
        config: CODEX_SCAN,
    },
    fail: Example {
        files: &[
            ("AGENTS.md", "too large"),
            (CONFIG, "project_doc_max_bytes = 4"),
        ],
        config: CODEX_SCAN,
    },
};

const INVALID_CONFIG: RuleSpec = RuleSpec {
    rule: &WLS005,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "A repo .codex/config.toml cannot be read, is invalid TOML, or has an invalid project document cap or fallback list.",
    hosts: &[HOST],
    source: "https://github.com/openai/codex/pull/8359 (project config layers, ADR-0014 section 2)",
    checked_on: "2026-12-10",
    counterparts: &[],
    pass: Example {
        files: &[("AGENTS.md", "keep"), (CONFIG, "project_doc_max_bytes = 4")],
        config: CODEX_SCAN,
    },
    fail: Example {
        files: &[
            ("AGENTS.md", "keep"),
            (CONFIG, "project_doc_max_bytes = -1"),
        ],
        config: CODEX_SCAN,
    },
};

pub const SPECS: &[RuleSpec] = &[CHAIN_SIZE, INVALID_CONFIG];

/// Report each selected endpoint's chain and return any additional checked files.
pub fn check(
    ctx: &Context,
    cwd: &Path,
    inputs: &[PathBuf],
    out: &mut Vec<Finding>,
) -> BTreeSet<String> {
    if !ctx.hosts.contains(HOST) {
        return BTreeSet::new();
    }
    let mut scan = Scan {
        ctx,
        scope: Scope::new(ctx, cwd, inputs),
        layers: BTreeMap::new(),
        used_layers: BTreeSet::new(),
        fallbacks: BTreeSet::new(),
    };
    for (directory, has_checked_file) in scan.scope.endpoints() {
        scan.check_directory(&directory, has_checked_file, out);
    }
    scan.report_config_problems(out);
    scan.fallbacks
}

/// Filesystem paths eligible for reporting, separate from inherited chain paths.
struct Scope<'a> {
    /// Whether each directory has been traversed with host-layout exemptions.
    directories: BTreeMap<PathBuf, bool>,
    files: BTreeSet<&'a Path>,
}

impl<'a> Scope<'a> {
    /// Reuse the installed spelling of checked files and find directories for fallback discovery.
    fn new(ctx: &'a Context, cwd: &Path, inputs: &[PathBuf]) -> Self {
        let mut directories = BTreeMap::new();
        let files: BTreeSet<_> = ctx.files.iter().map(|file| file.abs.as_path()).collect();
        if inputs.is_empty() {
            collect_directories(ctx, &ctx.root, &mut directories);
        } else {
            let mut physical_root = None;
            for input in inputs {
                let input = cwd.join(input);
                if !input.is_dir() {
                    continue;
                }
                let Ok(path) = walk::normalize_input(&input) else {
                    continue;
                };
                let Ok(installed) = walk::root_spelling(&ctx.root, &path, None, &mut physical_root)
                else {
                    continue;
                };
                collect_directories(ctx, &installed, &mut directories);
            }
        }
        Self { directories, files }
    }

    /// Track which endpoints have a checked file even with project docs disabled.
    fn endpoints(&self) -> BTreeMap<PathBuf, bool> {
        let mut endpoints: BTreeMap<_, _> = self
            .directories
            .keys()
            .map(|path| (path.clone(), false))
            .collect();
        for file in &self.files {
            if let Some(parent) = file.parent() {
                endpoints.insert(parent.to_owned(), true);
                if file.ends_with(CONFIG) {
                    if let Some(project) = parent.parent() {
                        endpoints.insert(project.to_owned(), true);
                    }
                }
            }
        }
        endpoints
    }

    /// A fallback may belong to the ordinary walk or be explicitly named.
    fn includes(&self, path: &Path) -> bool {
        self.files.contains(path)
            || path
                .parent()
                .is_some_and(|parent| self.directories.contains_key(parent))
    }

    /// A config or one of the standard instruction names explicitly selects its directory.
    fn selects(&self, directory: &Path) -> bool {
        self.directories.contains_key(directory)
            || self.files.contains(directory.join(CONFIG).as_path())
            || BUILTIN_NAMES
                .iter()
                .any(|name| self.files.contains(directory.join(name).as_path()))
    }

    /// Ordinary discovery already admits explicitly named files through walk exclusions.
    fn reports(&self, ctx: &Context, path: &Path, relative: &str) -> bool {
        self.files.contains(path) || !excluded(ctx, relative)
    }
}

/// Locate Codex endpoints without adding fallback names to standard host discovery.
fn collect_directories(ctx: &Context, start: &Path, directories: &mut BTreeMap<PathBuf, bool>) {
    let Some(inside_host) = initial_host_scope(&ctx.root, start) else {
        return;
    };
    let mut pending = vec![(start.to_owned(), inside_host)];
    while let Some((directory, inside_host)) = pending.pop() {
        if !ctx.root.starts_with(&directory)
            && report_path(&ctx.root, &directory)
                .is_some_and(|rel| excluded(ctx, &format!("{rel}/")))
        {
            continue;
        }
        match directories.entry(directory.clone()) {
            Entry::Vacant(entry) => {
                entry.insert(inside_host);
            },
            Entry::Occupied(mut entry) if inside_host && !*entry.get() => {
                entry.insert(true);
            },
            Entry::Occupied(_) => continue,
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let path = entry.path();
                if !pruned(&path, inside_host) && !has_git_marker(&path) {
                    let inside_host = (inside_host || is_host_dir(&path)) && path != ctx.root;
                    pending.push((path, inside_host));
                }
            }
        }
    }
}

/// Give an explicitly walked checkout its own pruning boundary.
fn initial_host_scope(root: &Path, start: &Path) -> Option<bool> {
    let mut ancestors = Vec::new();
    for directory in start.ancestors() {
        if directory == root || has_git_marker(directory) {
            return ancestors
                .into_iter()
                .rev()
                .try_fold(false, |inside_host, path| {
                    (!pruned(path, inside_host)).then(|| inside_host || is_host_dir(path))
                });
        }
        ancestors.push(directory);
    }
    Some(walk::markerless_host_root(start).is_some())
}

/// Mirror the host-layout exemption when finding extra endpoints.
fn is_host_dir(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|name| name.to_str()),
        Some(".claude" | ".cursor" | ".agents" | ".opencode")
    )
}

/// Skip the same generated and dependency directories as ordinary discovery.
fn pruned(path: &Path, inside_host: bool) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name == Some(".git")
        || (!inside_host
            && matches!(
                name,
                Some("node_modules" | "target" | "vendor" | ".venv" | "dist")
            ))
}

/// Recognize ordinary repositories and linked worktrees.
fn has_git_marker(path: &Path) -> bool {
    fs::metadata(path.join(".git")).is_ok_and(|marker| marker.is_file() || marker.is_dir())
}

/// Borrow the resolved per-key settings for one endpoint.
struct Effective<'a> {
    cap: usize,
    fallback_names: &'a [String],
}

impl<'a> Effective<'a> {
    /// Resolve each setting independently, starting with the closest project layer.
    fn for_chain(
        directories: &[&Path],
        project: &'a BTreeMap<PathBuf, Layer>,
        linter: &'a CodexConfig,
    ) -> Self {
        let layers = || {
            directories
                .iter()
                .filter_map(|directory| project.get(*directory))
        };
        let cap = layers()
            .find_map(|layer| layer.settings.project_doc_max_bytes)
            .or(linter.project_doc_max_bytes)
            .unwrap_or(DEFAULT_CAP);
        let fallback_names = layers()
            .find_map(|layer| layer.settings.project_doc_fallback_filenames.as_deref())
            .or(linter.project_doc_fallback_filenames.as_deref())
            .unwrap_or_default();
        Self {
            cap,
            fallback_names,
        }
    }
}

/// Cache project config parses and keep diagnostics separate from size findings.
struct Scan<'a> {
    ctx: &'a Context,
    scope: Scope<'a>,
    layers: BTreeMap<PathBuf, Layer>,
    used_layers: BTreeSet<PathBuf>,
    fallbacks: BTreeSet<String>,
}

impl Scan<'_> {
    fn visible_path(&self, path: &Path) -> Option<String> {
        report_path(&self.ctx.root, path).filter(|rel| self.scope.reports(self.ctx, path, rel))
    }

    /// Report on the selected local document only when it belongs to the scan.
    fn local_anchor(&self, local: Option<&Candidate>) -> Option<String> {
        local
            .filter(|file| {
                self.scope.files.contains(file.path.as_path())
                    || (file.fallback && self.scope.includes(&file.path))
            })
            .and_then(|file| self.visible_path(&file.path))
    }

    /// Only directory walks or explicit config arguments give the layer its own anchor.
    fn config_anchor(&self, directory: &Path) -> Option<String> {
        let config = directory.join(CONFIG);
        (self.layers[directory].exists
            && (self.scope.directories.contains_key(directory)
                || self.scope.files.contains(config.as_path())))
        .then(|| self.visible_path(&config))
        .flatten()
    }

    /// Use one endpoint's settings to select and charge each file in its ancestor chain.
    fn check_directory(
        &mut self,
        directory: &Path,
        has_checked_file: bool,
        out: &mut Vec<Finding>,
    ) {
        let directories = chain_directories(directory);
        for ancestor in &directories {
            self.layers
                .entry((*ancestor).to_owned())
                .or_insert_with(|| Layer::read(&ancestor.join(CONFIG)));
        }
        let settings = Effective::for_chain(&directories, &self.layers, &self.ctx.config.codex);
        let selected_directory = self.scope.selects(directory);
        if settings.cap == 0 {
            if selected_directory || has_checked_file {
                self.used_layers
                    .extend(directories.iter().map(|path| (*path).to_owned()));
            }
            return;
        }
        let local = Candidate::pick(directory, settings.fallback_names)
            .filter(|file| selected_directory || self.scope.includes(&file.path));
        let config = self.config_anchor(directory);
        if local.is_none() && config.is_none() {
            if selected_directory && !self.layers[directory].problems.is_empty() {
                self.used_layers.insert(directory.to_owned());
            }
            return;
        }
        let mut anchor = self.local_anchor(local.as_ref()).or(config);
        self.used_layers
            .extend(directories.iter().map(|path| (*path).to_owned()));
        let excluded_local = local.as_ref().is_some_and(|file| {
            report_path(&self.ctx.root, &file.path)
                .is_some_and(|rel| !self.scope.reports(self.ctx, &file.path, &rel))
        });
        let candidates = directories[1..]
            .iter()
            .rev()
            .filter_map(|path| Candidate::pick(path, settings.fallback_names))
            .map(|candidate| (candidate, false))
            .chain(local.map(|candidate| (candidate, true)));
        let mut budget = Budget::new(settings.cap);
        for (candidate, is_local) in candidates {
            if is_local && excluded_local && budget.lost.is_empty() {
                anchor = None;
            }
            charge_candidate(
                self.ctx,
                &self.scope,
                &mut self.fallbacks,
                &mut budget,
                candidate,
            );
        }
        if let Some(finding) = anchor.and_then(|path| budget.finding(path)) {
            out.push(finding);
        }
    }

    /// Report each invalid config key once even when several chains use that layer.
    fn report_config_problems(&self, out: &mut Vec<Finding>) {
        for directory in &self.used_layers {
            let layer = &self.layers[directory];
            let config = directory.join(CONFIG);
            let Some(path) = self.visible_path(&config) else {
                continue;
            };
            out.extend(layer.problems.iter().map(|problem| {
                Finding::new(INVALID_CONFIG.rule, INVALID_CONFIG.default, &path, problem)
                    .for_host(HOST)
                    .with_help("Recommendation. weaft-lint uses the next valid layer for invalid settings. Codex's handling of invalid project config is unverified.")
            }));
        }
    }
}

/// Chain accounting cannot depend on whether the candidate has a reportable path.
fn charge_candidate(
    ctx: &Context,
    scope: &Scope<'_>,
    fallbacks: &mut BTreeSet<String>,
    budget: &mut Budget,
    candidate: Candidate,
) {
    let relative = walk::relative_path(&ctx.root, &candidate.path).ok();
    let label = relative.as_deref().map_or_else(
        || candidate.path.to_string_lossy().into_owned(),
        walk::slash_path,
    );
    if candidate.fallback
        && relative
            .as_ref()
            .is_some_and(|path| path.to_str().is_some())
        && scope.includes(&candidate.path)
        && scope.reports(ctx, &candidate.path, &label)
    {
        fallbacks.insert(label.clone());
    }
    budget.charge(candidate, &label);
}

/// Independent of the lint root, use the nearest checkout or just the endpoint.
fn chain_directories(directory: &Path) -> Vec<&Path> {
    let Some(root) = directory
        .ancestors()
        .find(|ancestor| has_git_marker(ancestor))
    else {
        return vec![directory];
    };
    let mut directories: Vec<_> = directory
        .ancestors()
        .take_while(|ancestor| *ancestor != root)
        .collect();
    directories.push(root);
    directories
}

/// Resolve the installed path without relying on the process working directory.
fn report_path(root: &Path, path: &Path) -> Option<String> {
    let relative = walk::relative_path(root, path).ok()?;
    relative.to_str()?;
    Some(walk::slash_path(&relative))
}

/// Exclusions suppress the path's inventory and diagnostic entries.
fn excluded(ctx: &Context, rel: &str) -> bool {
    ctx.config
        .exclude
        .iter()
        .any(|prefix| path_prefix_matches(rel, prefix))
}

/// Parse one project layer without discarding a valid sibling setting.
#[derive(Default)]
struct Layer {
    exists: bool,
    settings: CodexConfig,
    problems: Vec<String>,
}

impl Layer {
    /// Unknown project settings belong to Codex and are ignored here.
    fn read(path: &Path) -> Self {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_file() => {},
            Ok(_) => return Self::default(),
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                return Self::default();
            },
            Err(error) => return Self::unreadable("inspect", &error),
        }
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => return Self::unreadable("read", &error),
        };
        let (settings, problems) = CodexConfig::project_layer(&bytes);
        Self {
            exists: true,
            settings,
            problems,
        }
    }

    fn unreadable(action: &str, error: &io::Error) -> Self {
        Self {
            problems: vec![format!("Cannot {action} Codex config: {error}")],
            ..Self::default()
        }
    }
}

/// A selected regular project document, with metadata for skips after exhaustion.
struct Candidate {
    path: PathBuf,
    bytes: usize,
    fallback: bool,
}

impl Candidate {
    /// Probe in priority order because even an empty regular file shadows the rest.
    fn pick(directory: &Path, fallbacks: &[String]) -> Option<Self> {
        BUILTIN_NAMES
            .into_iter()
            .map(|name| (name, false))
            .chain(
                fallbacks
                    .iter()
                    .map(|name| name.trim())
                    .filter(|name| valid_fallback(name))
                    .map(|name| (name, true)),
            )
            .find_map(|(name, fallback)| {
                let path = directory.join(name);
                let metadata = fs::metadata(&path).ok()?;
                metadata.is_file().then(|| Self {
                    path,
                    bytes: usize::try_from(metadata.len()).unwrap_or(usize::MAX),
                    fallback,
                })
            })
    }
}

/// Use the same name restrictions as the loader on this executor's platform.
fn valid_fallback(name: &str) -> bool {
    !(matches!(name, "" | "." | "..")
        || name.contains(['/', '\0'])
        || cfg!(windows) && name.contains(['\\', ':']))
}

/// Track root-first charging and explain exactly where the budget loses bytes.
struct Budget {
    cap: usize,
    remaining: usize,
    total: usize,
    lost: Vec<String>,
}

impl Budget {
    /// All selected files in a chain share one allowance.
    fn new(cap: usize) -> Self {
        Self {
            cap,
            remaining: cap,
            total: 0,
            lost: Vec::new(),
        }
    }

    /// A truncated whitespace prefix consumes no budget, even when its suffix is lost.
    fn charge(&mut self, file: Candidate, rel: &str) {
        if self.remaining == 0 {
            if file.bytes != 0 {
                self.total = self.total.saturating_add(file.bytes);
                self.lost.push(format!("skipped `{rel}`"));
            }
            return;
        }

        let Ok(data) = fs::read(file.path) else {
            return;
        };
        let read_bytes = self.remaining.min(data.len());
        let loaded = !String::from_utf8_lossy(&data[..read_bytes])
            .trim()
            .is_empty();
        if loaded {
            self.remaining -= read_bytes;
            self.total = self.total.saturating_add(data.len());
        }
        if read_bytes < data.len() && (loaded || !String::from_utf8_lossy(&data).trim().is_empty())
        {
            if !loaded {
                self.total = self.total.saturating_add(data.len());
            }
            self.lost.push(format!("truncated `{rel}`"));
        }
    }

    /// Report one finding on the endpoint, with all affected project documents.
    fn finding(self, path: String) -> Option<Finding> {
        (!self.lost.is_empty()).then(|| {
            Finding::new(
                CHAIN_SIZE.rule,
                CHAIN_SIZE.default,
                path,
                format!(
                    "Codex project instructions total {} bytes with a {}-byte limit. Codex {}.",
                    self.total,
                    self.cap,
                    self.lost.join(", "),
                ),
            )
            .for_host(HOST)
            .with_help(CHAIN_HELP)
        })
    }
}
