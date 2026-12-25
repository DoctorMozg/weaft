//! The instruction chain Codex loads for each directory.

use crate::config::CodexConfig;
use crate::context::Context;
use crate::finding::Finding;
use crate::rules::codex::layer::{Budget, Candidate, DocumentError, Layer};
use crate::rules::codex::scope::valid_fallbacks;
use crate::rules::codex::scope::{Scope, has_git_marker};
use crate::rules::codex::scope::{display_path, report_path};
use crate::rules::codex::{CONFIG, DEFAULT_CAP, HOST, INVALID_CONFIG};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Borrow the resolved per-key settings for one endpoint.
struct Effective<'a> {
    pub(crate) cap: usize,
    pub(crate) fallback_names: &'a [String],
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
pub(crate) struct Scan<'a> {
    pub(crate) ctx: &'a Context,
    pub(crate) scope: Scope<'a>,
    pub(crate) layers: BTreeMap<PathBuf, Layer>,
    pub(crate) used_layers: BTreeSet<PathBuf>,
    pub(crate) chain_files: BTreeSet<String>,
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
                    || ((file.fallback || self.ctx.emitted.is_some())
                        && self.scope.includes(&file.path))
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
    pub(crate) fn check_directory(
        &mut self,
        directory: &Path,
        has_checked_file: bool,
        out: &mut Vec<Finding>,
    ) {
        let bound = self.ctx.emitted.as_ref().map(|_| self.ctx.root.as_path());
        let directories = chain_directories(directory, bound);
        for ancestor in &directories {
            self.layers
                .entry((*ancestor).to_owned())
                .or_insert_with(|| Layer::read(&ancestor.join(CONFIG), bound));
        }
        let settings = Effective::for_chain(&directories, &self.layers, &self.ctx.config.codex);
        self.claim_configured_fallbacks(&[directory], settings.fallback_names);
        let selected_directory = self.scope.selects(directory, settings.fallback_names);
        if settings.cap == 0 {
            if selected_directory {
                // A walked directory can use fallbacks omitted from ordinary discovery.
                self.claim_configured_fallbacks(&directories[1..], settings.fallback_names);
            }
            if selected_directory || has_checked_file {
                self.used_layers
                    .extend(directories.iter().map(|path| (*path).to_owned()));
            }
            return;
        }
        let local = Candidate::pick(directory, settings.fallback_names);
        let local = match local {
            Ok(Some(file)) if !selected_directory && !self.scope.includes(&file.path) => Ok(None),
            Err(error) if !selected_directory && !self.scope.includes(&error.path) => Ok(None),
            other => other,
        };
        let config = self.config_anchor(directory);
        if matches!(local, Ok(None)) && config.is_none() {
            if selected_directory && !self.layers[directory].problems.is_empty() {
                self.used_layers.insert(directory.to_owned());
            }
            return;
        }
        self.claim_configured_fallbacks(&directories[1..], settings.fallback_names);
        self.used_layers
            .extend(directories.iter().map(|path| (*path).to_owned()));

        let local_file = local.as_ref().ok().and_then(Option::as_ref);
        let local_path = local.as_ref().map_or_else(
            |error| Some(error.path.as_path()),
            |candidate| candidate.as_ref().map(|file| file.path.as_path()),
        );
        let anchor = self.local_anchor(local_file);
        // An ancestor probe can fail before this endpoint reaches the budget pass.
        if self.ctx.emitted.is_some() {
            if let Some(path) = &anchor {
                self.chain_files.insert(path.clone());
            }
        }
        let anchor = anchor.or(config);
        let warning_anchor = local_path
            .and_then(|path| self.visible_path(path))
            .or_else(|| anchor.clone());
        let cap = settings.cap;
        let candidates = select_chain(&directories[1..], settings.fallback_names, local);
        match candidates
            .and_then(|candidates| self.check_budget(directory, &candidates, cap, anchor))
        {
            Ok(finding) => out.extend(finding),
            Err(error) => out.extend(error.finding(self.ctx, warning_anchor)),
        }
    }

    /// A configured fallback can belong to Codex even when its probe is skipped.
    fn claim_configured_fallbacks(&self, directories: &[&Path], names: &[String]) {
        let pending = &self.ctx.unreadable_candidates.pending_fallbacks;
        if pending.is_empty() || names.is_empty() {
            return;
        }
        for directory in directories {
            for name in valid_fallbacks(names) {
                let path = directory.join(name);
                if self.scope.includes(&path) {
                    if let Some(failure) =
                        self.visible_path(&path).and_then(|rel| pending.get(&rel))
                    {
                        failure.claimed_by_codex.set(true);
                    }
                }
            }
        }
    }

    /// Record selected documents that the ordinary inventory may not include.
    fn check_budget(
        &mut self,
        directory: &Path,
        candidates: &[Candidate],
        cap: usize,
        mut anchor: Option<String>,
    ) -> Result<Option<Finding>, DocumentError> {
        for candidate in candidates.iter().filter(|file| {
            (file.fallback || self.ctx.emitted.is_some()) && self.scope.includes(&file.path)
        }) {
            if let Some(path) = self.visible_path(&candidate.path) {
                self.chain_files.insert(path);
            }
        }
        let mut budget = Budget::new(cap);
        for candidate in candidates {
            let relative = display_path(&self.ctx.root, &candidate.path);
            if candidate.path.parent() == Some(directory)
                && budget.lost.is_empty()
                && report_path(&self.ctx.root, &candidate.path)
                    .is_some_and(|path| !self.scope.reports(self.ctx, &candidate.path, &path))
            {
                anchor = None;
            }
            budget
                .charge(candidate, &relative)
                .map_err(|error| DocumentError {
                    path: candidate.path.clone(),
                    action: "read",
                    error,
                })?;
        }
        Ok(anchor.and_then(|path| budget.finding(path, self.ctx.emitted.is_some())))
    }

    /// Report each invalid config key once even when several chains use that layer.
    pub(crate) fn report_config_problems(&self, out: &mut Vec<Finding>) {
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

/// Resolve every applicable probe before attempting even the first read.
fn select_chain(
    ancestors: &[&Path],
    fallback_names: &[String],
    local: Result<Option<Candidate>, DocumentError>,
) -> Result<Vec<Candidate>, DocumentError> {
    ancestors
        .iter()
        .rev()
        .map(|path| Candidate::pick(path, fallback_names))
        .chain(std::iter::once(local))
        .filter_map(Result::transpose)
        .collect()
}

/// Emitted output supplies its own project root. Native chains use the nearest checkout.
fn chain_directories<'a>(directory: &'a Path, bound: Option<&Path>) -> Vec<&'a Path> {
    let mut directories = Vec::new();
    for ancestor in directory.ancestors() {
        directories.push(ancestor);
        if bound.map_or_else(|| has_git_marker(ancestor), |root| root == ancestor) {
            return directories;
        }
    }
    vec![directory]
}
