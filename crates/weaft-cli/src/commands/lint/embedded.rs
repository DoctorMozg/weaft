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

use crate::compile::merge::{Member, MemberKind};
use crate::compile::output::CompileOutput;
use crate::compile::plugin_filter::PluginFilter;
use crate::paths::filesystem_member_path;

#[derive(Default)]
pub(super) struct AuthoredEvidence(BTreeMap<PathBuf, Vec<Finding>>);

impl AuthoredEvidence {
    pub(super) fn observe(&mut self, artifact: &Artifact, text: &str) {
        let path = &artifact.source_path;
        let findings =
            weaft_lint::check_authored(&path.to_string_lossy(), text, artifact.kind, true);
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
                let frontmatter = self
                    .0
                    .remove(&artifact.source_path)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|finding| (finding, Some(artifact.source_path.as_path())));
                let companions = if authoring && artifact.kind == ArtifactKind::Skill {
                    weaft_lint::check_authored_companions(
                        &project.root,
                        &artifact.source_path,
                        &artifact.body,
                    )
                } else {
                    Vec::new()
                };
                let companions = companions.into_iter().map(|finding| (finding, None));
                for (finding, native_path) in frontmatter.chain(companions) {
                    if finding.rule() != &rules::WLS010 && !authoring {
                        continue;
                    }
                    let path = native_path.unwrap_or_else(|| Path::new(&finding.path));
                    let path = path.strip_prefix(&project.root).unwrap_or(path);
                    let location =
                        located(&filesystem_member_path(path), finding.line, finding.column);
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
    plugins: BTreeMap<String, Option<bool>>,
    marketplace: Option<String>,
    incomplete_companion_roots: Vec<String>,
    rendered_paths: BTreeMap<String, Vec<String>>,
}

impl TargetEvidence {
    pub(super) fn new(
        project: &Project,
        compiled: &mut CompileOutput,
        filter: &PluginFilter,
    ) -> Self {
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
        let mut rendered_paths: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for finding in &compiled.diags {
            if let Some(path) = finding
                .location
                .as_ref()
                .filter(|_| finding.rule() == &rules::WLX006)
            {
                rendered_paths
                    .entry(path.clone())
                    .or_default()
                    .push(finding.message.clone());
            }
        }
        Self {
            host: compiled.host.id,
            plugins,
            marketplace,
            incomplete_companion_roots: std::mem::take(&mut compiled.incomplete_companion_roots),
            rendered_paths,
        }
    }

    pub(super) fn findings(
        self,
        project: &Project,
        members: &BTreeMap<PathBuf, Member>,
        profiles: &[&'static str],
        existing: &[Diagnostic],
    ) -> Vec<Diagnostic> {
        let (files, assets) = file_evidence(project, members);
        let findings = CompilerInput {
            host: self.host,
            profiles,
            files,
            assets,
            marketplace: self.marketplace,
            plugins: self.plugins,
        }
        .lint_with_incomplete_companions(&self.incomplete_companion_roots);
        let artifacts = authored_artifacts(project);
        findings
            .into_iter()
            .filter_map(|mut finding| {
                let plugin_from_path = installed_plugin(&finding.path, project);
                let member = members.get(Path::new(&finding.path));
                let related_source = finding
                    .related_path
                    .as_deref()
                    .and_then(|path| members.get(Path::new(path)))
                    .and_then(unique_source)
                    .map(|source| source.source_path.as_str());
                finding.explain_related(related_source);
                let source = member.and_then(unique_source);
                if repeated_path_finding(&self.rendered_paths, &finding, source) {
                    return None;
                }
                if let (Some(MemberKind::Companion { plugin, .. }), Some(origin)) =
                    (member.map(|member| &member.kind), source)
                {
                    return Some(companion_diagnostic(finding, origin, plugin.as_deref()));
                }
                let origin = source
                    .and_then(|entry| {
                        artifacts.get(&(
                            entry.source_path.clone(),
                            entry.kind.as_str(),
                            entry.artifact.as_str(),
                        ))
                    })
                    .copied()
                    .flatten();
                if let Some((plugin, artifact)) = origin {
                    return (!superseded(&finding, artifact, plugin, existing)).then(|| {
                        diagnostic(finding)
                            .with_artifact(artifact.kind, &artifact.frontmatter.name)
                            .with_source_location(project_source_path(project, artifact))
                            .with_plugin(plugin)
                    });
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

fn repeated_path_finding(
    rendered: &BTreeMap<String, Vec<String>>,
    finding: &Finding,
    source: Option<&SourceEntry>,
) -> bool {
    finding.rule() == &rules::WLX006
        && source
            .and_then(|source| rendered.get(&source.source_path))
            .is_some_and(|messages| messages.contains(&finding.message))
}

fn companion_diagnostic(
    finding: Finding,
    origin: &SourceEntry,
    plugin: Option<&str>,
) -> Diagnostic {
    let mut diagnostic = diagnostic(finding);
    if origin.kind == "companion" {
        diagnostic = diagnostic.with_artifact(ArtifactKind::Skill, &origin.artifact);
    }
    diagnostic
        .with_source_location(&origin.source_path)
        .with_plugin(plugin)
}

fn unique_source(member: &Member) -> Option<&SourceEntry> {
    match member.sources.as_slice() {
        [source] => Some(source),
        _ => None,
    }
}

fn file_evidence(
    project: &Project,
    members: &BTreeMap<PathBuf, Member>,
) -> (Vec<CompiledFile>, BTreeMap<String, AssetEvidence>) {
    let path = if project.root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        &project.root
    };
    let root = path.canonicalize().ok();
    let mut files = Vec::new();
    let mut assets = BTreeMap::new();
    for (path, member) in members {
        let path = filesystem_member_path(path);
        let contents = match &member.kind {
            MemberKind::LegacyAsset(source) => source
                .canonicalize()
                .ok()
                .filter(|source| root.as_ref().is_some_and(|root| source.starts_with(root)))
                .and_then(|source| std::fs::read_to_string(source).ok()),
            _ => std::str::from_utf8(&member.contents)
                .ok()
                .map(str::to_owned),
        };
        if !matches!(member.kind, MemberKind::Artifact) {
            assets.insert(
                path.clone(),
                AssetEvidence {
                    contents: contents.clone(),
                    executable: Some(member.mode & 0o111 != 0),
                },
            );
        }
        files.push(CompiledFile { path, contents });
    }
    (files, assets)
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
        filesystem_member_path(source.strip_prefix(&project.root).unwrap_or(source))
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
