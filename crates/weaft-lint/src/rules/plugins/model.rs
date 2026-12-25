//! Plugin manifests and marketplaces read from the scanned files.

use crate::context::{CheckedFile, Context};
use crate::file_kind::FileKind;
use crate::finding::{Finding, Severity};
use crate::hosts::rules::Rule;
use crate::paths::normalize_from;
use crate::rules::plain_files::plain_metadata;
use crate::rules::plugins::{HOST, MANIFEST, MARKET};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) struct Manifest<'a> {
    pub(crate) file: &'a CheckedFile,
    pub(crate) data: Value,
}

pub(crate) struct Marketplace<'a> {
    pub(crate) file: &'a CheckedFile,
    pub(crate) root: &'a str,
    pub(crate) name: String,
    pub(crate) version: Option<String>,
    pub(crate) entries: Vec<MarketplaceEntry>,
    pub(crate) complete: bool,
}

pub(crate) struct MarketplaceEntry {
    pub(crate) name: String,
    pub(crate) root: Option<String>,
    pub(crate) data: Value,
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Dependency<'a> {
    pub(crate) name: &'a str,
    pub(crate) marketplace: Option<&'a str>,
}

pub(crate) struct Plugins<'a> {
    pub(crate) ctx: &'a Context,
    pub(crate) manifests: BTreeMap<&'a str, Manifest<'a>>,
    pub(crate) markets: Vec<Marketplace<'a>>,
}

impl<'a> Plugins<'a> {
    pub(crate) fn collect(ctx: &'a Context) -> Self {
        let mut manifests = BTreeMap::new();
        let mut markets = Vec::new();
        for file in ctx.files.iter().filter(|file| ctx.host_reads(HOST, file)) {
            match file.kind {
                FileKind::PluginManifest => {
                    let Some(root) = layout_root(&file.rel, MANIFEST) else {
                        continue;
                    };
                    if let Ok(data @ Value::Object(_)) = serde_json::from_str(&file.contents) {
                        manifests.insert(root, Manifest { file, data });
                    }
                },
                FileKind::MarketplaceManifest => {
                    if let Some(market) = Marketplace::parse(file) {
                        markets.push(market);
                    }
                },
                _ => {},
            }
        }
        Self {
            ctx,
            manifests,
            markets,
        }
    }

    pub(crate) fn location(&self, root: &str) -> Option<(&Marketplace<'_>, &MarketplaceEntry)> {
        unique(self.markets.iter().flat_map(|market| {
            market.entries.iter().filter_map(move |entry| {
                (entry.root.as_deref() == Some(root)).then_some((market, entry))
            })
        }))
    }

    pub(crate) fn local_availability(
        &self,
        market: Option<&Marketplace<'_>>,
        name: &str,
    ) -> Option<bool> {
        if self.ctx.virtual_assets.is_some() {
            return self
                .ctx
                .compiler_plugins
                .get(name)
                .copied()
                .unwrap_or_else(|| {
                    (market.is_some() || self.ctx.compiler_marketplace.is_some()).then_some(false)
                });
        }
        let market = market?;
        let mut matches = market.entries.iter().filter(|entry| entry.name == name);
        let Some(entry) = matches.next() else {
            return market.complete.then_some(false);
        };
        if matches.next().is_some() {
            return None;
        }
        let root = entry.root.as_deref()?;
        match plain_metadata(&self.ctx.root, Path::new(root)) {
            Ok(Some(metadata)) => Some(metadata.is_dir()),
            Ok(None) => Some(false),
            Err(_) => None,
        }
    }
}

impl<'a> Marketplace<'a> {
    pub(crate) fn parse(file: &'a CheckedFile) -> Option<Self> {
        let root = layout_root(&file.rel, MARKET)?;
        let data: Value = serde_json::from_str(&file.contents).ok()?;
        let name = data.get("name").and_then(Value::as_str)?.to_owned();
        let entries = data.get("plugins").and_then(Value::as_array)?;
        let parsed: Vec<_> = entries
            .iter()
            .filter_map(|entry| {
                let name = entry.get("name")?.as_str()?.to_owned();
                let source = entry.get("source")?;
                let root = source.as_str().and_then(|source| {
                    if (source == "." || source.starts_with("./"))
                        && !source.split('/').any(|part| part == "..")
                    {
                        normalize_from(root, source)
                    } else {
                        None
                    }
                });
                Some(MarketplaceEntry {
                    name,
                    root,
                    data: entry.clone(),
                })
            })
            .collect();
        let version = version(&data)
            .or_else(|| data.get("metadata").and_then(version))
            .map(str::to_owned);
        Some(Self {
            file,
            root,
            name,
            version,
            complete: parsed.len() == entries.len(),
            entries: parsed,
        })
    }
}

pub(crate) fn unique<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next()?;
    items.next().is_none().then_some(first)
}

fn layout_root<'a>(path: &'a str, layout: &str) -> Option<&'a str> {
    let root = path.strip_suffix(layout)?;
    if root.is_empty() {
        Some(root)
    } else {
        root.strip_suffix('/')
    }
}

pub(crate) fn manifest_name<'a>(manifest: &'a Manifest<'_>) -> Option<&'a str> {
    manifest.data.get("name").and_then(Value::as_str)
}

pub(crate) fn version(value: &Value) -> Option<&str> {
    value
        .get("version")
        .and_then(Value::as_str)
        .filter(|version| !version.is_empty())
}

pub(crate) fn dependency(value: &Value) -> Option<Dependency<'_>> {
    let (name, marketplace) = if let Some(text) = value.as_str() {
        text.split_once('@')
            .map_or((text, None), |(name, market)| (name, Some(market)))
    } else {
        let namespace = match value.get("marketplace") {
            Some(value) => Some(value.as_str()?),
            None => None,
        };
        (value.get("name")?.as_str()?, namespace)
    };
    (identifier(name) && marketplace.is_none_or(identifier))
        .then_some(Dependency { name, marketplace })
}

pub(crate) fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

pub(crate) fn warning(rule: &'static Rule, path: &str, message: String) -> Finding {
    Finding::new(rule, Severity::Warning, path, message).for_host(HOST)
}
