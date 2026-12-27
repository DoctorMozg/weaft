use super::artifact::Artifact;
use super::collection::{Collection, Plugin, marks_literal_markdown};
use super::manifest::ProjectInfo;
use super::shared_resource::SharedResource;
use crate::diag::Diagnostic;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;

/// A fully-loaded weaft project: the `weaft.yaml` info plus every compiled artifact.
#[derive(Debug, Clone)]
pub struct Project {
    pub info: ProjectInfo,
    /// Every artifact, kind-tagged. Skills, subagents, and (later) singleton config all live
    /// here so the pipeline is uniform across the nine [`ArtifactKind`] variants.
    pub artifacts: Vec<Artifact>,
    /// Absolute path to the project root (directory containing `weaft.yaml`).
    pub root: PathBuf,
    /// The plugin collection when `weaft.yaml` sets `plugins_dir:`; `None` for flat projects.
    pub collection: Option<Collection>,
    /// Parse-time warnings, reported by every command.
    pub warnings: Vec<Diagnostic>,
}

/// One compilation unit: the flat project, a collection's project level, or one plugin.
/// A borrowed, `Copy` view, so passes take `&Project` and loop [`Project::units`].
#[derive(Debug, Clone, Copy)]
pub struct Unit<'a> {
    pub project: &'a Project,
    pub plugin: Option<&'a Plugin>,
}

impl<'a> Unit<'a> {
    /// The plugin's effective info, else the project's.
    pub fn info(self) -> &'a ProjectInfo {
        self.plugin.map_or(&self.project.info, |p| &p.info)
    }

    /// The unit's own artifacts (a collection's project level holds only its singletons).
    pub fn artifacts(self) -> &'a [Artifact] {
        self.plugin.map_or(self.project.artifacts.as_slice(), |p| {
            p.artifacts.as_slice()
        })
    }

    /// The directory the unit's sources live in: the plugin directory, else the project root.
    pub fn source_dir(self) -> &'a Path {
        self.plugin
            .map_or(self.project.root.as_path(), |p| p.dir.as_path())
    }

    /// The plugin name, `None` for the project-level unit.
    pub fn plugin_name(self) -> Option<&'a str> {
        self.plugin.map(|p| p.name.as_str())
    }

    pub(crate) fn is_literal_markdown(self, source: &Path) -> bool {
        self.plugin.is_some_and(|plugin| {
            marks_literal_markdown(&plugin.dir, &plugin.manifest.literal_markdown, source)
        })
    }

    /// Validated package resources for this consumer.
    pub fn shared_resources(self) -> impl Iterator<Item = &'a SharedResource> {
        self.project
            .collection
            .iter()
            .flat_map(|collection| &collection.shared_resources)
            .filter(move |resource| {
                self.plugin_name()
                    .is_some_and(|plugin| resource.serves(plugin))
            })
    }

    /// The unit's `Skill`-kind artifacts, in declaration order.
    pub fn skills(self) -> impl Iterator<Item = &'a Artifact> {
        self.artifacts()
            .iter()
            .filter(|a| a.kind == ArtifactKind::Skill)
    }

    pub(crate) fn directory_skill_root(self, owner: &'a Artifact) -> Option<&'a Path> {
        let relative = owner.source_path.strip_prefix(self.source_dir()).ok()?;
        let mut parts = relative.iter();
        if owner.kind == ArtifactKind::Skill
            && parts
                .next()
                .is_some_and(|part| part == ArtifactKind::Skill.as_str())
            && parts.next().is_some()
            && parts.next().is_some_and(|part| part == "SKILL.md")
            && parts.next().is_none()
        {
            owner.source_path.parent()
        } else {
            None
        }
    }

    /// The unit's `Subagent`-kind artifacts, in declaration order.
    pub fn agents(self) -> impl Iterator<Item = &'a Artifact> {
        self.artifacts()
            .iter()
            .filter(|a| a.kind == ArtifactKind::Subagent)
    }
}

impl Project {
    /// Whether `weaft.yaml` set `plugins_dir:` (only the parse gate can create a collection).
    pub fn is_collection(&self) -> bool {
        self.collection.is_some()
    }

    /// The project-level unit, then one unit per plugin, sorted by name. A flat project has one.
    pub fn units(&self) -> Vec<Unit<'_>> {
        let mut units = vec![Unit {
            project: self,
            plugin: None,
        }];
        if let Some(collection) = &self.collection {
            units.extend(collection.plugins.iter().map(|plugin| Unit {
                project: self,
                plugin: Some(plugin),
            }));
        }
        units
    }

    /// The name a flat project uses as its implicit plugin: `plugin.name`, else the project name.
    pub fn implicit_plugin_name(&self) -> &str {
        self.info
            .plugin
            .as_ref()
            .map_or(self.info.name.as_str(), |p| p.name.as_str())
    }
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod unit_tests;
