//! Per-target inventory of what a unit writes, and its reference graph.

use super::super::error::invalid;
use crate::diag::{Diagnostic, WeftError};
use crate::fs;
use crate::ir::{Project, unit_hosts};
use crate::pipeline::emit::output_path;
use crate::pipeline::resolve::{Scope, resolve};
use minijinja::Error;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;

pub(super) type Entries = BTreeMap<String, BTreeMap<String, Vec<String>>>;

#[derive(Default)]
pub(super) struct Package {
    entries: Entries,
    pub(super) assets: BTreeMap<String, PathBuf>,
}

#[derive(Default)]
pub(super) struct Graph {
    edges: BTreeMap<String, BTreeSet<String>>,
    pub(super) warnings: Vec<Diagnostic>,
}

impl Graph {
    pub(super) fn connect(&mut self, from: &str, to: &str) -> Result<(), Error> {
        let mut stack = vec![to];
        let mut seen = BTreeSet::new();
        while let Some(node) = stack.pop() {
            if node == from {
                return Err(invalid(format!(
                    "cyclic operation reference: {from} -> {to}"
                )));
            }
            if seen.insert(node) {
                if let Some(next) = self.edges.get(node) {
                    stack.extend(next.iter().map(String::as_str));
                }
            }
        }
        self.edges.entry(from.into()).or_default().insert(to.into());
        Ok(())
    }
}

/// The resolved output for one target. Queries do not create dependency edges.
#[derive(Clone)]
pub struct Inventory {
    pub(super) host: &'static str,
    pub(super) packages: Arc<BTreeMap<String, Package>>,
    pub(super) graph: Arc<Mutex<Graph>>,
}

impl Inventory {
    pub fn new(project: &Project, host: &HostCapabilities) -> Result<Self, WeftError> {
        let mut packages = BTreeMap::new();
        for unit in project.units() {
            if unit.plugin.is_some() && !unit_hosts(unit).iter().any(|h| h.id == host.id) {
                continue;
            }
            let mut package = Package::default();
            for artifact in unit.artifacts() {
                if !artifact.frontmatter.targets.supports(host.id) {
                    continue;
                }
                let resolved = resolve(artifact, host, Scope::for_unit(unit));
                if !resolved.writes_file() {
                    continue;
                }
                let kind = artifact.kind.serde_name();
                let name = &artifact.frontmatter.name;
                let path = output_path(&resolved, name)
                    .to_string_lossy()
                    .replace('\\', "/");
                let entries = package.entries.entry(kind.into()).or_default();
                entries.entry(name.clone()).or_default().push(path);
                if artifact.kind == ArtifactKind::McpServer {
                    for server in unit.info().mcp_servers.keys() {
                        package
                            .entries
                            .entry("mcp".into())
                            .or_default()
                            .insert(server.clone(), vec![server.clone()]);
                    }
                }
            }
            if unit.skills().next().is_some() {
                for asset in fs::list_assets(unit.source_dir())? {
                    package.assets.insert(
                        asset.relative.to_string_lossy().replace('\\', "/"),
                        asset.absolute,
                    );
                }
            }
            packages.insert(unit.plugin_name().unwrap_or_default().to_owned(), package);
        }
        Ok(Self {
            host: host.id,
            packages: Arc::new(packages),
            graph: Arc::default(),
        })
    }

    pub fn take_warnings(&self) -> Vec<Diagnostic> {
        std::mem::take(
            &mut self
                .graph
                .lock()
                .expect("operation graph poisoned")
                .warnings,
        )
    }

    pub(super) fn lookup(
        &self,
        owner: &str,
        kind: &str,
        name: &str,
    ) -> Result<Option<(String, String)>, Error> {
        let package = self
            .packages
            .get(owner)
            .ok_or_else(|| invalid(format!("unknown package {owner}")))?;
        let paths = |pkg: &Package| {
            pkg.entries
                .get(kind)
                .and_then(|names| names.get(name))
                .cloned()
                .unwrap_or_default()
        };
        let mut matches: Vec<_> = paths(package)
            .into_iter()
            .map(|p| (owner.to_owned(), p))
            .collect();
        if matches.len() > 1 {
            return Err(invalid(format!(
                "ambiguous {kind} {name} for {}",
                self.host
            )));
        }
        Ok(matches.pop())
    }
}
