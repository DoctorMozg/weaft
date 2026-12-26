//! What one compile needs besides the target, and the host selection that precedes it.

use super::findings::artifact_render_message;
use super::plugin_filter::PluginFilter;
use crate::paths::filesystem_member_path;
use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use weaft_core::companions::SourceDiscovery;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::ir::{Artifact, Project, Unit};
use weaft_core::params::{self, ParamValues};
use weaft_core::pipeline::resolve::{Scope, resolve};
use weaft_core::render;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules;

/// What one compile needs besides the target: the project, parsed `--param` overrides, whether
/// `--target` was passed explicitly, and the active `--plugin` filter.
pub(crate) struct CompileInput<'a> {
    pub project: &'a Project,
    pub overrides: &'a [(String, String)],
    pub explicit_target: bool,
    pub strict_migration: bool,
    pub filter: &'a PluginFilter,
    pub(crate) flat_params: Option<ParamValues>,
    sources: OnceCell<SourceDiscovery>,
}

impl<'a> CompileInput<'a> {
    pub(crate) fn new(
        project: &'a Project,
        overrides: &'a [(String, String)],
        explicit_target: bool,
        filter: &'a PluginFilter,
    ) -> Self {
        Self {
            project,
            overrides,
            explicit_target,
            strict_migration: false,
            filter,
            flat_params: None,
            sources: OnceCell::new(),
        }
    }

    /// Like [`Self::new`], but reuses a discovery the caller already built.
    pub(crate) fn with_sources(
        project: &'a Project,
        overrides: &'a [(String, String)],
        explicit_target: bool,
        filter: &'a PluginFilter,
        sources: SourceDiscovery,
    ) -> Self {
        Self {
            sources: OnceCell::from(sources),
            ..Self::new(project, overrides, explicit_target, filter)
        }
    }

    // Select before package planning so dispatch, collisions and emission see the same inventory.
    pub(crate) fn selected_project(
        &self,
        host: &HostCapabilities,
        findings: &mut Vec<Diagnostic>,
    ) -> Option<Project> {
        self.select_guarded_artifacts(host, findings, false)
    }

    pub(super) fn select_guarded_artifacts(
        &self,
        host: &HostCapabilities,
        findings: &mut Vec<Diagnostic>,
        linting: bool,
    ) -> Option<Project> {
        let mut omitted = BTreeSet::new();
        for unit in self.project.units() {
            if !unit_supports_host(unit, host.id) {
                continue;
            }
            let mut guarded = unit
                .artifacts()
                .iter()
                .filter(|a| a.frontmatter.when.is_some() && a.frontmatter.targets.supports(host.id))
                .peekable();
            if guarded.peek().is_none() {
                continue;
            }
            let included = self.filter.includes(unit.plugin_name());
            let overrides = self.selection_overrides(linting, included);
            let values = params::resolve_for_selection(&unit.info().parameters, &overrides);
            if !linting && included {
                if let Some(error) = &values.error {
                    findings.push(
                        Diagnostic::error(&rules::WLT001, error.to_string())
                            .with_host(host.id)
                            .with_plugin(unit.plugin_name()),
                    );
                }
            }
            for artifact in guarded {
                let cell = resolve(artifact, host, Scope::for_unit(unit));
                if linting && !included && !(cell.layout.merge && cell.writes_file()) {
                    continue;
                }
                let enabled = if linting {
                    render::lint_artifact_enabled_for(artifact, host, &values)
                } else {
                    render::artifact_enabled_for(artifact, host, &values.values).map(Some)
                };
                match enabled {
                    Ok(Some(true)) => continue,
                    Ok(_) => (),
                    Err(error) => {
                        // Unselected dependency roles report their errors only on lookup.
                        if !included && cell.is_reference_file() {
                            continue;
                        }
                        if included || (cell.layout.merge && cell.writes_file()) {
                            findings.push(self.condition_finding(
                                artifact,
                                host.id,
                                unit.plugin_name().filter(|_| included),
                                &error,
                            ));
                        }
                    },
                }
                omitted.insert(&artifact.source_path);
            }
        }
        self.without_artifacts(&omitted)
    }

    pub(super) fn selection_overrides(
        &self,
        linting: bool,
        included: bool,
    ) -> Cow<'_, [(String, String)]> {
        if linting && !included {
            Cow::Owned(
                self.overrides
                    .iter()
                    .filter(|(name, _)| self.project.info.parameters.contains_key(name))
                    .cloned()
                    .collect(),
            )
        } else {
            Cow::Borrowed(self.overrides)
        }
    }

    fn condition_finding(
        &self,
        artifact: &Artifact,
        host: &'static str,
        plugin: Option<&str>,
        error: &WeftError,
    ) -> Diagnostic {
        let path = artifact
            .source_path
            .strip_prefix(&self.project.root)
            .unwrap_or(&artifact.source_path);
        Diagnostic::error(&rules::WLT001, artifact_render_message(error))
            .with_host(host)
            .with_plugin(plugin)
            .with_location(filesystem_member_path(path))
    }

    fn without_artifacts(&self, omitted: &BTreeSet<&PathBuf>) -> Option<Project> {
        if omitted.is_empty() {
            return None;
        }
        let mut project = self.project.clone();
        let keep = |artifact: &Artifact| !omitted.contains(&artifact.source_path);
        project.artifacts.retain(keep);
        if let Some(collection) = &mut project.collection {
            for plugin in &mut collection.plugins {
                plugin.artifacts.retain(keep);
            }
        }
        Some(project)
    }

    pub(crate) fn for_project<'b>(&'b self, project: &'b Project) -> CompileInput<'b> {
        CompileInput {
            strict_migration: self.strict_migration,
            flat_params: self.flat_params.clone(),
            ..CompileInput::with_sources(
                project,
                self.overrides,
                self.explicit_target,
                self.filter,
                self.sources().clone(),
            )
        }
    }

    pub(crate) fn sources(&self) -> &SourceDiscovery {
        self.sources
            .get_or_init(|| SourceDiscovery::new(self.project))
    }
}

pub(super) fn unit_supports_host(unit: Unit<'_>, host: &str) -> bool {
    unit.plugin.is_none() || unit.info().targets.supports(host)
}
