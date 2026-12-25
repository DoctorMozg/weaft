//! Read-side layout metadata, independent of compiler emission paths.

mod evidence;
mod matching;
mod packages;
mod table;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use self::evidence::{PluginScope, manifest, marketplace, marketplace_plugins, marketplace_source};
use self::matching::{matches_suffix, native_target_layout, plugin_component};
use self::packages::{
    ANTIGRAVITY_PACKAGE, CLAUDE_LOCAL_SETTINGS, CLAUDE_SETTINGS, CODEX_PROJECT_HOOKS,
    CURSOR_PACKAGE, CURSOR_PROJECT_HOOKS, OPENCODE_AGENTS_PLURAL, PACKAGE_AGENT_KINDS,
    PACKAGE_AGENT_READERS,
};
use crate::file_kind::FileKind;
use crate::hosts::{emitted_project_kind, resolve_host};
use crate::paths::{normalize_from, strip_layout_root, supported_path};

pub(crate) use self::evidence::is_evidence;
pub(crate) use self::matching::{Discovered, classify_installed};
pub(crate) use self::packages::{EVIDENCE_PATHS, HOST_TARGET_LAYOUTS};
pub(crate) use self::table::{
    ANTIGRAVITY_AGENTS, ANTIGRAVITY_RULES, ANTIGRAVITY_SKILLS, CURSOR_SUBAGENT_PRECEDENCE, Entry,
    OPENCODE_INSTRUCTION_PRECEDENCE, PI_AGENTS, PI_SKILLS, PRECEDENCE, PrecedenceScope, TABLE,
    entry_reads, entry_reads_path,
};

/// Evidence local to one inventory. A root records only the hosts evidenced for that package.
#[derive(Default)]
pub(crate) struct Discovery {
    plugins: BTreeMap<String, PluginScope>,
    indexes: BTreeMap<String, &'static Entry>,
    emitted_host: Option<&'static str>,
    native_links: BTreeSet<String>,
    nested_checkouts: BTreeSet<String>,
}

impl Discovery {
    /// Build from installed relative paths and the text of any readable evidence files.
    pub fn new<'a>(
        files: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
        emitted_host: Option<&str>,
    ) -> Self {
        Self {
            emitted_host: emitted_host.and_then(resolve_host),
            ..Self::default()
        }
        .with_evidence(files, |_, _, _| false)
    }

    pub(crate) fn native<'a>(
        files: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
        nested_checkouts: BTreeSet<String>,
        skill_payload: impl Fn(&str, &str, &str) -> bool,
    ) -> Self {
        Self {
            nested_checkouts,
            ..Self::default()
        }
        .with_evidence(files, skill_payload)
    }
    pub(crate) fn record_symlinks(&mut self, links: BTreeSet<String>) {
        self.native_links = links;
    }

    fn checkout_root(&self, rel: &str) -> &str {
        std::iter::successors(Some(rel), |path| {
            path.rsplit_once('/').map(|(parent, _)| parent)
        })
        .find_map(|path| self.nested_checkouts.get(path))
        .map_or("", String::as_str)
    }

    /// Selected native symlinks, including unresolved targets.
    pub(crate) fn symlinks(&self) -> impl Iterator<Item = &str> {
        self.native_links.iter().map(String::as_str)
    }

    /// Use the first enclosing package boundary, even when it proves another host.
    pub fn plugin_root(&self, host: &str, rel: &str) -> Option<&str> {
        let (root, scope) = self.enclosing_plugin(rel)?;
        scope.hosts.contains(host).then_some(root)
    }

    fn enclosing_plugin(&self, rel: &str) -> Option<(&str, &PluginScope)> {
        let boundary = self.checkout_root(rel);
        if rel == boundary || !supported_path(rel) {
            return None;
        }
        let mut child = rel;
        loop {
            let directory = child
                .rsplit_once('/')
                .map_or("", |(directory, _)| directory);
            if let Some((root, hosts)) = self.plugins.get_key_value(directory) {
                return Some((root, hosts));
            }
            if directory == boundary {
                return None;
            }
            child = directory;
        }
    }

    fn matches_codex_sources(&self, root: &str, document: Option<&Value>) -> bool {
        marketplace_plugins(document).any(|plugin| {
            let Some(path) = marketplace_source("codex", plugin)
                .and_then(|relative| normalize_from(root, relative))
            else {
                return false;
            };
            self.checkout_root(root) == self.checkout_root(&path)
                && self.plugins.get(&path).is_some_and(|scope| {
                    scope.hosts.contains("codex") && !scope.hosts.contains("claude-code")
                })
        })
    }

    /// Find the stable primary kind and all documented readers for a relative path.
    pub fn classify(&self, rel: &str) -> Option<Discovered> {
        if self.emitted_host.is_none() {
            let local = strip_layout_root(rel, self.checkout_root(rel)).unwrap_or(rel);
            if let Some(found) = classify_installed(local) {
                return Some(found);
            }
        }
        if supported_path(rel) {
            if let Some(entry) = self.new_layout(rel) {
                return Some(Discovered {
                    entry,
                    automatic: true,
                });
            }
        }
        let host = self.emitted_host?;
        let kind = emitted_project_kind(host, rel)?.ok()?;
        let entry = TABLE
            .iter()
            .chain(HOST_TARGET_LAYOUTS)
            .find(|entry| entry.kind == kind && entry_reads(host, entry))?;
        Some(Discovered {
            entry,
            automatic: matches!(host, "antigravity" | "pi"),
        })
    }

    /// Native Cursor package agents and Antigravity co-readers use their own dialects.
    pub(crate) fn additional_target_layouts(
        &self,
        rel: &str,
        kind: FileKind,
    ) -> impl Iterator<Item = (&'static str, FileKind)> + Clone {
        let supported = self.emitted_host.is_none() && supported_path(rel);
        let package = supported
            .then(|| self.package_entry(rel))
            .flatten()
            .filter(|entry| {
                matches!(
                    entry.kind,
                    FileKind::AntigravityAgent | FileKind::ClaudeSubagent | FileKind::CursorAgent
                )
            })
            .into_iter()
            .flat_map(|entry| {
                let antigravity_reads = entry_reads(ANTIGRAVITY_PACKAGE.host, entry);
                PACKAGE_AGENT_READERS
                    .into_iter()
                    .zip(PACKAGE_AGENT_KINDS)
                    .filter_map(move |(reader, kind)| {
                        ((antigravity_reads || reader.host == CURSOR_PACKAGE.host)
                            && entry_reads(reader.host, entry))
                        .then_some((reader.host, kind))
                    })
            });
        let installed = supported
            .then(|| strip_layout_root(rel, self.checkout_root(rel)))
            .flatten()
            .and_then(native_target_layout)
            .filter(|entry| entry.kind != kind)
            .and_then(|entry| Some((entry.primary?, entry.kind)));
        package.chain(installed)
    }

    /// The kind `host` reads this file as when that differs from its primary layout.
    pub(crate) fn native_alternate_kind(
        &self,
        host: &str,
        rel: &str,
        kind: FileKind,
    ) -> Option<FileKind> {
        self.additional_target_layouts(rel, kind)
            .find_map(|(reader, kind)| (reader == host).then_some(kind))
    }

    pub(crate) fn reads_native_layout(&self, host: &str, entry: &Entry, rel: &str) -> bool {
        entry_reads_path(host, entry, rel)
            || self
                .additional_target_layouts(rel, entry.kind)
                .any(|(reader, _)| reader == host)
    }

    fn package_entry(&self, rel: &str) -> Option<&'static Entry> {
        let (root, scope) = self.enclosing_plugin(rel)?;
        plugin_component(strip_layout_root(rel, root)?, scope)
    }

    fn new_layout(&self, rel: &str) -> Option<&'static Entry> {
        if let Some(entry) = self.indexes.get(rel) {
            return Some(entry);
        }
        if let Some((root, entry)) = self.local_manifest(rel) {
            if entry.primary != Some(ANTIGRAVITY_PACKAGE.host) {
                return self.accepts(entry).then_some(entry);
            }
            if self
                .plugins
                .get(root)
                .and_then(|scope| scope.antigravity_manifest)
                == Some(entry.pattern)
            {
                return Some(entry);
            }
        }
        if let Some(entry) = self.package_entry(rel) {
            return Some(entry);
        }
        [
            &CLAUDE_SETTINGS,
            &CLAUDE_LOCAL_SETTINGS,
            &CURSOR_PROJECT_HOOKS,
            &CODEX_PROJECT_HOOKS,
            &OPENCODE_AGENTS_PLURAL,
        ]
        .into_iter()
        .filter(|entry| self.accepts(entry))
        .find(|entry| {
            if self.emitted_host.is_some() {
                return !entry.pattern.contains('*') && rel == entry.pattern;
            }
            let local = strip_layout_root(rel, self.checkout_root(rel)).unwrap_or(rel);
            let path: Vec<_> = local.split('/').collect();
            matches_suffix(entry.pattern.rsplit('/'), &path)
        })
    }

    fn local_manifest<'a>(&self, path: &'a str) -> Option<(&'a str, &'static Entry)> {
        manifest(path).filter(|(root, _)| self.checkout_root(path) == self.checkout_root(root))
    }

    pub(crate) fn local_marketplace<'a>(&self, path: &'a str) -> Option<(&'a str, &'static Entry)> {
        marketplace(path).filter(|(root, _)| {
            supported_path(path) && self.checkout_root(path) == self.checkout_root(root)
        })
    }

    fn accepts(&self, entry: &Entry) -> bool {
        self.emitted_host
            .is_none_or(|host| entry.primary == Some(host))
    }
}

#[cfg(test)]
#[path = "matching_tests.rs"]
pub(crate) mod tests;
