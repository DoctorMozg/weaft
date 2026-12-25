//! The per-unit render context and the state a render leaves behind.

use crate::companions::{CompanionFinding, SourceDiscovery};
use crate::ir::{Artifact, ProjectInfo, Unit};
use crate::params::ParamValues;
use crate::pipeline::resolve::Scope;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use weaft_hosts::capability::HostCapabilities;

/// Plugin facts visible to templates as `{{ plugin.* }}` inside a plugin unit of a collection.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct PluginView<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub version: Option<&'a str>,
}

/// Everything one render needs besides the artifact itself.
#[derive(Debug, Clone)]
pub struct RenderCtx<'a> {
    /// The whole project's metadata: `{{ project.* }}`.
    pub project: &'a ProjectInfo,
    sources: SourceDiscovery,
    pub host: &'a HostCapabilities,
    pub params: &'a ParamValues,
    /// Root of the shared `fragments/` table.
    pub project_root: &'a Path,
    /// Loader root for flat sources (directory skills keep their own directory).
    pub source_dir: &'a Path,
    pub plugin: Option<PluginView<'a>>,
    pub(crate) scope: Scope<'a>,
    pub(crate) copied: CopiedCompanions,
}

impl<'a> RenderCtx<'a> {
    /// What `read_companion` copied into `skill` since the last call: one entry per file, with the
    /// finding its text raised.
    pub fn take_copied_companions(&self, skill: &Artifact) -> Vec<Option<CompanionFinding>> {
        self.copied.take(&skill.source_path)
    }

    pub(crate) fn sources(&self) -> &SourceDiscovery {
        &self.sources
    }

    /// The context for rendering `unit`'s artifacts on `host`. A plugin unit loads flat sources
    /// from its plugin directory and exposes `{{ plugin.* }}`; a flat or project-level unit loads
    /// from the project root and has no `plugin` variable (ADR-0012 item 4,
    /// ADR-0013 amendment 2026-12-12).
    pub fn for_unit(unit: Unit<'a>, host: &'a HostCapabilities, params: &'a ParamValues) -> Self {
        Self::with_sources(unit, host, params, &SourceDiscovery::new(unit.project))
    }

    pub fn with_sources(
        unit: Unit<'a>,
        host: &'a HostCapabilities,
        params: &'a ParamValues,
        sources: &SourceDiscovery,
    ) -> Self {
        Self {
            project: &unit.project.info,
            sources: sources.clone(),
            host,
            params,
            project_root: &unit.project.root,
            source_dir: unit.source_dir(),
            plugin: unit.plugin.map(|plugin| PluginView {
                name: &plugin.name,
                description: plugin.manifest.description.as_deref().unwrap_or(""),
                version: plugin.manifest.version.as_deref(),
            }),
            scope: Scope::for_unit(unit),
            copied: CopiedCompanions::default(),
        }
    }
}

/// The owning `SKILL.md` and the skill-relative path of a copied companion.
type CopyKey = (PathBuf, String);

/// Companions copied into skill bodies during a render, with the finding each one raised.
#[derive(Debug, Clone, Default)]
pub(crate) struct CopiedCompanions(Arc<Mutex<BTreeMap<CopyKey, Option<CompanionFinding>>>>);

impl CopiedCompanions {
    pub(super) fn record(&self, owner: &Path, path: &str, finding: Option<CompanionFinding>) {
        let key = (owner.to_path_buf(), path.to_owned());
        self.0
            .lock()
            .expect("copied companions poisoned")
            .insert(key, finding);
    }

    pub(crate) fn take(&self, owner: &Path) -> Vec<Option<CompanionFinding>> {
        let mut copied = self.0.lock().expect("copied companions poisoned");
        let all = std::mem::take(&mut *copied);
        let (own, rest): (BTreeMap<_, _>, _) =
            all.into_iter().partition(|((skill, _), _)| skill == owner);
        *copied = rest;
        own.into_values().collect()
    }
}

/// A flat-project render context rooted at `root`, for the unit tests below.
#[cfg(test)]
pub(super) fn flat_ctx<'a>(
    project: &'a ProjectInfo,
    host: &'a HostCapabilities,
    params: &'a ParamValues,
    root: &'a Path,
) -> RenderCtx<'a> {
    let loaded = crate::ir::Project {
        info: project.clone(),
        artifacts: Vec::new(),
        root: root.to_path_buf(),
        collection: None,
        warnings: Vec::new(),
    };
    RenderCtx {
        project,
        sources: SourceDiscovery::new(&loaded),
        host,
        params,
        project_root: root,
        source_dir: root,
        plugin: None,
        scope: Scope::Project,
        copied: CopiedCompanions::default(),
    }
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod tests;
