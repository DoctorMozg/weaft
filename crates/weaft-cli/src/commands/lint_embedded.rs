//! Translate the compiler's source and output inventory into reusable lint inputs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Artifact, Project};
use weaft_core::pipeline::resolve::Placement;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;
use weaft_hosts::sourcemap::SourceEntry;
use weaft_lint::{AssetEvidence, CompiledFile, CompilerInput, Finding};

use super::build::{MergedFile, normalize_separators, selected_assets};
use super::pipeline::CompileOutput;
use super::plugin_filter::PluginFilter;

#[derive(Default)]
pub(super) struct AuthoredEvidence(BTreeMap<PathBuf, Vec<Finding>>);

impl AuthoredEvidence {
    pub(super) fn observe(&mut self, artifact: &Artifact, text: &str) {
        let path = &artifact.source_path;
        let findings =
            weaft_lint::check_authored(&normalize_separators(path), text, artifact.kind, true);
        if !findings.is_empty() {
            self.0.insert(path.clone(), findings);
        }
    }

    pub(super) fn findings(
        mut self,
        project: &Project,
        filter: &PluginFilter,
        profiles: &[&str],
    ) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        let authoring = profiles.contains(&"authoring");
        for unit in project
            .units()
            .into_iter()
            .filter(|unit| filter.includes(unit.plugin_name()))
        {
            for artifact in unit.artifacts() {
                let mut findings = self.0.remove(&artifact.source_path).unwrap_or_default();
                if authoring && artifact.kind == ArtifactKind::Skill {
                    findings.extend(weaft_lint::check_authored_companions(
                        &project.root,
                        &artifact.source_path,
                        &artifact.body,
                    ));
                }
                let path = artifact
                    .source_path
                    .strip_prefix(&project.root)
                    .unwrap_or(&artifact.source_path);
                for finding in findings {
                    if finding.rule() != &rules::WLS010 && !authoring {
                        continue;
                    }
                    let location =
                        located(&normalize_separators(path), finding.line, finding.column);
                    out.push(
                        diagnostic(finding)
                            .with_artifact(artifact.kind, &artifact.frontmatter.name)
                            .with_source_location(location)
                            .with_plugin(unit.plugin_name()),
                    );
                }
            }
        }
        out
    }
}

pub(super) struct TargetEvidence {
    host: &'static str,
    assets: BTreeMap<String, AssetEvidence>,
    plugins: BTreeMap<String, Option<bool>>,
    marketplace: Option<String>,
}

impl TargetEvidence {
    pub(super) fn new(project: &Project, compiled: &CompileOutput, filter: &PluginFilter) -> Self {
        let path = if project.root.as_os_str().is_empty() {
            Path::new(".")
        } else {
            &project.root
        };
        let root = path.canonicalize().ok();
        let mut assets = BTreeMap::new();
        for (path, asset) in selected_assets(&compiled.assets, filter) {
            let contents = std::fs::canonicalize(&asset.source)
                .ok()
                .filter(|source| root.as_ref().is_some_and(|root| source.starts_with(root)))
                .and_then(|source| std::fs::read_to_string(source).ok());
            // Build copies bytes without promising an executable install mode.
            assets.insert(
                path,
                AssetEvidence {
                    contents,
                    executable: None,
                },
            );
        }
        let mut plugins = BTreeMap::new();
        let mut marketplace = None;
        if let Some(collection) = &project.collection {
            marketplace = collection
                .marketplace
                .as_ref()
                .map(|market| market.name.clone());
            for plugin in &collection.plugins {
                let name = plugin.name.as_str();
                let available = if filter.includes(Some(name)) {
                    Some(
                        compiled
                            .package_paths
                            .get(name)
                            .is_some_and(|paths| !paths.is_empty())
                            || compiled
                                .inline
                                .get(name)
                                .is_some_and(|items| !items.is_empty()),
                    )
                } else if compiled.entries.iter().any(|entry| {
                    entry.plugin.as_deref() == Some(name)
                        && matches!(entry.placement, Placement::Package | Placement::Inline)
                }) {
                    None
                } else {
                    Some(false)
                };
                plugins.insert(plugin.name.clone(), available);
            }
        }
        Self {
            host: compiled.host.id,
            assets,
            plugins,
            marketplace,
        }
    }

    pub(super) fn findings(
        self,
        project: &Project,
        merged: BTreeMap<PathBuf, MergedFile>,
        profiles: &[&'static str],
        existing: &[Diagnostic],
    ) -> Vec<Diagnostic> {
        let (files, sources) = surviving_files(merged, &self.assets);
        let findings = weaft_lint::lint_compiled(CompilerInput {
            host: self.host,
            profiles,
            files,
            assets: self.assets,
            marketplace: self.marketplace,
            plugins: self.plugins,
        });
        let artifacts = authored_artifacts(project);
        findings
            .into_iter()
            .filter_map(|finding| {
                let plugin_from_path = installed_plugin(&finding.path, project);
                let origin = sources
                    .get(&finding.path)
                    .and_then(|entries| match entries.as_slice() {
                        [entry] => artifacts.get(&(
                            entry.source_path.clone(),
                            entry.kind.as_str(),
                            entry.artifact.as_str(),
                        )),
                        _ => None,
                    })
                    .copied()
                    .flatten();
                if let Some((plugin, artifact)) = origin {
                    if superseded(&finding, artifact, plugin, existing) {
                        return None;
                    }
                    return Some(
                        diagnostic(finding)
                            .with_artifact(artifact.kind, &artifact.frontmatter.name)
                            .with_source_location(project_source_path(project, artifact))
                            .with_plugin(plugin),
                    );
                }
                let location = located(&finding.path, finding.line, finding.column);
                Some(
                    diagnostic(finding)
                        .with_location(location)
                        .with_plugin(plugin_from_path),
                )
            })
            .collect()
    }
}

fn surviving_files(
    merged: BTreeMap<PathBuf, MergedFile>,
    assets: &BTreeMap<String, AssetEvidence>,
) -> (Vec<CompiledFile>, BTreeMap<String, Vec<SourceEntry>>) {
    let mut files = Vec::new();
    let mut sources = BTreeMap::new();
    for (path, file) in merged {
        let path = normalize_separators(&path);
        if assets.contains_key(&path) {
            continue;
        }
        sources.insert(path.clone(), file.sources);
        files.push(CompiledFile {
            path,
            contents: String::from_utf8(file.contents).ok(),
        });
    }
    files.extend(assets.iter().map(|(path, evidence)| CompiledFile {
        path: path.clone(),
        contents: evidence.contents.clone(),
    }));
    (files, sources)
}

type SourceArtifact<'a> = (Option<&'a str>, &'a Artifact);

fn authored_artifacts(
    project: &Project,
) -> BTreeMap<(String, &str, &str), Option<SourceArtifact<'_>>> {
    let mut artifacts = BTreeMap::new();
    for unit in project.units() {
        for artifact in unit.artifacts() {
            let name = artifact.frontmatter.name.as_str();
            let path = project_source_path(project, artifact);
            artifacts
                .entry((path, artifact.kind.serde_name(), name))
                .and_modify(|origin| *origin = None)
                .or_insert(Some((unit.plugin_name(), artifact)));
        }
    }
    artifacts
}

fn project_source_path(project: &Project, artifact: &Artifact) -> String {
    let source = &artifact.source_path;
    if source == Path::new(&format!("<manifest:{}>", artifact.frontmatter.name)) {
        "weaft.yaml".to_owned()
    } else {
        normalize_separators(source.strip_prefix(&project.root).unwrap_or(source))
    }
}

fn installed_plugin<'a>(path: &str, project: &'a Project) -> Option<&'a str> {
    let (name, _) = path.strip_prefix("plugins/")?.split_once('/')?;
    project
        .collection
        .as_ref()?
        .plugins
        .iter()
        .find(|plugin| plugin.name == name)
        .map(|plugin| plugin.name.as_str())
}

fn superseded(
    finding: &Finding,
    artifact: &Artifact,
    plugin: Option<&str>,
    existing: &[Diagnostic],
) -> bool {
    // Native-only parse, required-field and budget checks are excluded by the registry.
    // Emitted field evidence must match the concrete field the compiler already reported.
    let Some(field) = finding.field.as_deref() else {
        return false;
    };
    existing.iter().any(|diagnostic| {
        diagnostic.plugin.as_deref() == plugin
            && diagnostic.artifact.as_ref().is_some_and(|subject| {
                subject.kind == artifact.kind && subject.name == artifact.frontmatter.name
            })
            && diagnostic.field_covers(finding.host, field)
            && !(diagnostic.rule() == &rules::WLC005
                && finding
                    .host
                    .and_then(|host| artifact.frontmatter.targets.override_for(host))
                    .is_some_and(|overrides| overrides.get(field).is_some()))
    })
}

fn located(path: &str, line: Option<usize>, column: Option<usize>) -> String {
    match (line, column) {
        (Some(line), Some(column)) => format!("{path}:{line}:{column}"),
        (Some(line), None) => format!("{path}:{line}"),
        _ => path.to_owned(),
    }
}

fn diagnostic(finding: Finding) -> Diagnostic {
    let mut diagnostic = Diagnostic::embedded_warning(finding.rule(), finding.message);
    if let Some(host) = finding.host {
        diagnostic = diagnostic.with_host(host);
    }
    if let Some(help) = finding.help {
        diagnostic = diagnostic.with_help(help);
    }
    diagnostic
}
