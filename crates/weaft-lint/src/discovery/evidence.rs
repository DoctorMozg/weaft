//! Plugin and marketplace evidence: which hosts a package root is proven to serve.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::Discovery;
use super::packages::{
    ANTIGRAVITY_HOOK_PATH, ANTIGRAVITY_MANIFEST_SCHEMA, ANTIGRAVITY_PACKAGE,
    ANTIGRAVITY_ROOT_MANIFEST, ANTIGRAVITY_ROOT_PLUGIN, ANTIGRAVITY_VENDOR_MANIFEST,
    ANTIGRAVITY_VENDOR_PLUGIN, CLAUDE_MARKETPLACE, CLAUDE_PLUGIN, CODEX_MARKETPLACE, CODEX_PLUGIN,
    CURSOR_MARKETPLACE, CURSOR_PLUGIN, LEGACY_CODEX_MARKETPLACE,
};
use super::table::Entry;
use crate::paths::{has_extension, normalize_from, strip_layout_root, supported_path};

#[derive(Default)]
pub(super) struct PluginScope {
    pub(super) hosts: BTreeSet<&'static str>,
    hooks: BTreeMap<&'static str, BTreeSet<String>>,
    pub(super) antigravity_manifest: Option<&'static str>,
}

impl PluginScope {
    fn add_antigravity_manifest(&mut self, manifest: &Entry) {
        self.hosts.insert(ANTIGRAVITY_PACKAGE.host);
        self.antigravity_manifest.get_or_insert(manifest.pattern);
    }

    fn add_host(&mut self, host: &'static str, manifest: Option<&Value>) {
        self.hosts.insert(host);
        let Some(hooks) = manifest.and_then(|doc| doc.get("hooks")) else {
            return;
        };
        let paths = hooks
            .as_array()
            .map_or_else(|| std::slice::from_ref(hooks), Vec::as_slice);
        let paths = paths.iter().filter_map(Value::as_str).filter_map(|path| {
            normalize_from("", path).filter(|path| has_extension(path, &["json"]))
        });
        if host == "claude-code" {
            self.hooks.entry(host).or_default().extend(paths);
        } else {
            // Manifests precede marketplace entries for hosts whose field replaces the default.
            self.hooks.entry(host).or_insert_with(|| paths.collect());
        }
    }

    pub(super) fn reads_hook(&self, host: &str, component: &str) -> bool {
        if !self.hosts.contains(host) {
            return false;
        }
        if host == ANTIGRAVITY_PACKAGE.host {
            return component == ANTIGRAVITY_HOOK_PATH;
        }
        let default = component == "hooks/hooks.json";
        self.hooks.get(host).map_or(default, |paths| {
            (host == "claude-code" && default) || paths.contains(component)
        })
    }
}

impl Discovery {
    pub(super) fn with_evidence<'a>(
        mut self,
        files: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
        skill_payload: impl Fn(&str, &str, &str) -> bool,
    ) -> Self {
        let evidence: Vec<_> = files
            .into_iter()
            .filter(|(path, _)| is_evidence(path))
            .filter(|(path, _)| supported_path(path))
            .collect();
        let mut bare_antigravity_roots = BTreeSet::new();
        for &(path, contents) in &evidence {
            let Some((root, entry)) = self.local_manifest(path) else {
                continue;
            };
            let Some(host) = entry.primary else { continue };
            if !self.accepts(entry)
                || (host == ANTIGRAVITY_PACKAGE.host
                    && self.emitted_host.is_some()
                    && !emitted_package_root(root))
            {
                continue;
            }
            match entry.pattern {
                ANTIGRAVITY_ROOT_MANIFEST => {
                    if self.emitted_host.is_some() || native_bare_antigravity(contents) {
                        bare_antigravity_roots.insert(root);
                    }
                },
                ANTIGRAVITY_VENDOR_MANIFEST => self
                    .plugins
                    .entry(root.to_owned())
                    .or_default()
                    .add_antigravity_manifest(entry),
                _ => {
                    let document = contents.and_then(parse_json);
                    self.plugins
                        .entry(root.to_owned())
                        .or_default()
                        .add_host(host, document.as_ref());
                },
            }
        }
        // Vendor evidence wins at the same root. Visit bare parents before their skill payloads.
        for root in bare_antigravity_roots {
            if !self.in_antigravity_skill(root, &skill_payload) {
                self.plugins
                    .entry(root.to_owned())
                    .or_default()
                    .add_antigravity_manifest(&ANTIGRAVITY_ROOT_PLUGIN);
            }
        }
        for (path, contents) in evidence {
            self.add_marketplace(path, contents);
        }
        self
    }

    fn in_antigravity_skill(
        &self,
        root: &str,
        skill_payload: &impl Fn(&str, &str, &str) -> bool,
    ) -> bool {
        let Some(parent) = self.plugin_root(ANTIGRAVITY_PACKAGE.host, root) else {
            return false;
        };
        strip_layout_root(root, parent)
            .and_then(|component| component.strip_prefix("skills/"))
            .and_then(|skills| skills.split('/').next())
            .is_some_and(|name| skill_payload(self.checkout_root(root), parent, name))
    }

    fn add_marketplace(&mut self, path: &str, contents: Option<&str>) {
        let Some((root, mut entry)) = self.local_marketplace(path) else {
            return;
        };
        let document = contents.and_then(parse_json);
        let document = document.as_ref();
        if entry.primary == Some("claude-code")
            && (self.emitted_host == Some("codex")
                || document.is_some_and(codex_marketplace)
                || self.matches_codex_sources(root, document))
        {
            entry = &LEGACY_CODEX_MARKETPLACE;
        }
        let Some(host) = entry.primary else { return };
        if !self.accepts(entry) {
            return;
        }
        self.indexes.insert(path.to_owned(), entry);
        let prefix = document
            .filter(|_| host == "cursor")
            .and_then(|doc| doc.pointer("/metadata/pluginRoot"))
            .and_then(Value::as_str);
        let market_root = match prefix {
            Some(prefix) => normalize_from(root, prefix),
            None => Some(root.to_owned()),
        };
        let Some(market_root) = market_root else {
            return;
        };
        for plugin in marketplace_plugins(document) {
            let Some(plugin_root) = marketplace_source(host, plugin)
                .and_then(|relative| normalize_from(&market_root, relative))
            else {
                continue;
            };
            if self.checkout_root(root) != self.checkout_root(&plugin_root) {
                continue;
            }
            self.plugins
                .entry(plugin_root)
                .or_default()
                .add_host(host, Some(plugin));
        }
    }
}

fn emitted_package_root(root: &str) -> bool {
    root.is_empty()
        || matches!(root.split_once('/'), Some(("plugins", name)) if !name.contains('/'))
}

fn native_bare_antigravity(contents: Option<&str>) -> bool {
    contents
        .and_then(parse_json)
        .as_ref()
        .and_then(|doc| doc.get("$schema"))
        .and_then(Value::as_str)
        == Some(ANTIGRAVITY_MANIFEST_SCHEMA)
}

pub(super) fn manifest(path: &str) -> Option<(&str, &'static Entry)> {
    evidence_layout(
        path,
        &[
            &CLAUDE_PLUGIN,
            &CURSOR_PLUGIN,
            &CODEX_PLUGIN,
            &ANTIGRAVITY_VENDOR_PLUGIN,
        ],
    )
    .or_else(|| {
        let (root, entry) = evidence_layout(path, &[&ANTIGRAVITY_ROOT_PLUGIN])?;
        (!root
            .split('/')
            .any(|dir| dir.starts_with('.') && dir.ends_with("-plugin")))
        .then_some((root, entry))
    })
}

pub(super) fn marketplace(path: &str) -> Option<(&str, &'static Entry)> {
    evidence_layout(
        path,
        &[&CLAUDE_MARKETPLACE, &CURSOR_MARKETPLACE, &CODEX_MARKETPLACE],
    )
}

fn evidence_layout<'a>(
    path: &'a str,
    entries: &[&'static Entry],
) -> Option<(&'a str, &'static Entry)> {
    entries.iter().find_map(|entry| {
        let root = path.strip_suffix(entry.pattern)?;
        if root.is_empty() {
            Some((root, *entry))
        } else {
            Some((root.strip_suffix('/')?, *entry))
        }
    })
}

pub(crate) fn is_evidence(path: &str) -> bool {
    manifest(path).is_some() || marketplace(path).is_some()
}

fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

pub(super) fn marketplace_plugins(document: Option<&Value>) -> impl Iterator<Item = &Value> {
    document
        .and_then(|doc| doc.get("plugins"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn codex_marketplace(document: &Value) -> bool {
    marketplace_plugins(Some(document)).any(|plugin| {
        let source = plugin.pointer("/source/source").and_then(Value::as_str);
        source == Some("local") || (source.is_some() && plugin.get("policy").is_some())
    })
}

pub(super) fn marketplace_source<'a>(host: &str, plugin: &'a Value) -> Option<&'a str> {
    let source = plugin.get("source")?;
    match source.as_str() {
        Some(path) if host == "cursor" || path == "." || path.starts_with("./") => Some(path),
        None if host == "cursor" => source.get("path")?.as_str(),
        None if host == "codex" && source.get("source")?.as_str()? == "local" => {
            source.get("path")?.as_str()
        },
        Some(_) | None => None,
    }
}
