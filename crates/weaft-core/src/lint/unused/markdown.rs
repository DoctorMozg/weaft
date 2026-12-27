//! Markdown that ships with a skill or a plugin, whose `params.<name>` references count as uses.

use super::references::{References, add_text};
use crate::companions::{SourceDiscovery, TemplateSelection, declared_fragments};
use crate::fragments::{check_fragment_root, fragment_files};
use crate::fs::CompanionFile;
use crate::ir::{Artifact, Unit, unit_hosts};
use crate::lint::conditions::LintScope;
use crate::lint::hosts::artifact_hosts;
use crate::pipeline::resolve::{Placement, Scope, resolve};
use crate::plugin::files::renders_markdown;
use crate::source_text::frontmatter::companion_header;
use crate::variants::markdown;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::variants::variant_path;

pub(super) fn add_companion_sources(
    unit: Unit<'_>,
    sources: &SourceDiscovery,
    lint: LintScope<'_>,
    references: &mut References,
) {
    let scope = Scope::for_unit(unit);
    let reads = CompanionReads::new(unit, sources);
    for skill in unit.skills() {
        let hosts: Vec<_> = artifact_hosts(unit, &skill.frontmatter.targets)
            .into_iter()
            .map(|host| lint.host(host))
            .filter(|host| {
                let resolved = resolve(skill, host, scope);
                lint.includes(skill, host)
                    && (resolved.ships_companions(host) || (reads.of(skill) && resolved.renders()))
            })
            .collect();
        if hosts.is_empty() {
            continue;
        }
        // The compile pass reports discovery and header errors with the owning host.
        let Ok(discovered) = sources.companions(skill, unit, false) else {
            continue;
        };
        let files = hosts.iter().flat_map(|host| {
            discovered
                .variants
                .select(host.id)
                .filter_map(|(logical, candidate)| candidate.filter(|_| markdown(logical)))
                .map(|candidate| (host.id, &candidate.file))
        });
        add_markdown_sources(files, sources, references);
        add_include_only_sources(
            &discovered.include_only_markdown,
            &hosts,
            sources,
            references,
        );
    }
}

/// Finds the skills that call `read_companion`, whose companions can render on any host.
struct CompanionReads<'a> {
    unit: Unit<'a>,
    sources: &'a SourceDiscovery,
    fragments: Vec<(String, String)>,
    declared: Vec<String>,
}

impl<'a> CompanionReads<'a> {
    fn new(unit: Unit<'a>, sources: &'a SourceDiscovery) -> Self {
        let root = &unit.project.root;
        let fragments = check_fragment_root(root, unit.project.is_collection())
            .ok()
            .and_then(|()| fragment_files(root).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(name, path)| {
                let name = match variant_path(Path::new(&name)) {
                    Ok(Some((logical, _))) => logical.to_string_lossy().into_owned(),
                    _ => name,
                };
                Some((name, std::fs::read_to_string(path).ok()?))
            })
            .collect();
        Self {
            unit,
            sources,
            fragments,
            declared: declared_fragments(unit.info()),
        }
    }

    /// Follows fragments by name, so a computed include of a listed name counts as well.
    fn of(&self, skill: &Artifact) -> bool {
        if self.sources.is_literal_markdown(&skill.source_path) {
            return false;
        }
        let mut pending = vec![skill.body.clone()];
        pending.push(self.declared.join("\n"));
        if let Ok(discovered) = self.sources.companions(skill, self.unit, false) {
            let companions = discovered.variants.authored_members().map(|c| &c.file);
            pending.extend(
                companions
                    .chain(&discovered.include_only_markdown)
                    .filter(|file| {
                        markdown(&file.authored)
                            && !self.sources.is_literal_markdown(&file.authored)
                    })
                    .filter_map(|file| std::fs::read_to_string(&file.target).ok()),
            );
        }
        let mut seen = BTreeSet::new();
        while let Some(text) = pending.pop() {
            if text.contains("read_companion") {
                return true;
            }
            for (index, (name, body)) in self.fragments.iter().enumerate() {
                if text.contains(name.as_str()) && seen.insert(index) {
                    pending.push(body.clone());
                }
            }
        }
        false
    }
}

fn add_include_only_sources(
    files: &[CompanionFile],
    hosts: &[&HostCapabilities],
    sources: &SourceDiscovery,
    references: &mut References,
) {
    for file in files {
        let selected: Vec<_> = hosts
            .iter()
            .filter(|host| sources.is_selected_markdown(&file.authored, &file.target, host.id))
            .map(|host| host.id)
            .collect();
        let follow_ordinary = references.fragments.is_some()
            && !sources.is_variant(&file.authored, &file.target)
            && hosts.first().is_some_and(|host| {
                sources.select_template(&file.authored, host.id) == TemplateSelection::Ordinary
            });
        if selected.is_empty() && !follow_ordinary {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file.target) else {
            continue;
        };
        if selected.is_empty() {
            references.follow_fragments(&text, hosts.iter().map(|host| host.id));
        } else {
            add_text(&text, &mut references.bodies);
            references.follow_fragments(&text, selected);
        }
    }
}

fn markdown_source(sources: &SourceDiscovery, file: &CompanionFile, host: &'static str) -> bool {
    !sources.is_variant(&file.authored, &file.target)
        || sources.is_selected_markdown(&file.authored, &file.target, host)
}

pub(super) fn add_plugin_sources(
    unit: Unit<'_>,
    sources: &SourceDiscovery,
    lint: LintScope<'_>,
    references: &mut References,
) {
    let Some(plugin) = unit.plugin else {
        return;
    };
    let hosts = unit_hosts(unit)
        .into_iter()
        .map(|host| lint.host(host))
        .filter(|host| {
            host.package.is_some_and(|spec| spec.plugin_files)
                && unit.artifacts().iter().any(|artifact| {
                    let resolved = resolve(artifact, host, Scope::for_unit(unit));
                    artifact.frontmatter.targets.supports(host.id)
                        && lint.includes(artifact, host)
                        && !resolved.is_reference_file()
                        && matches!(resolved.placement, Placement::Package | Placement::Inline)
                })
        });
    let files = hosts.flat_map(|host| {
        let local = plugin
            .root_files
            .files
            .select(host.id)
            .filter(|(logical, _)| renders_markdown(logical));
        let shared = unit
            .shared_resources()
            .flat_map(|resource| resource.files.select(host.id))
            .filter(|(logical, _)| markdown(logical));
        local
            .chain(shared)
            .filter_map(move |(_, source)| source.map(|file| (host.id, file)))
    });
    add_markdown_sources(files, sources, references);
}

fn add_markdown_sources<'a>(
    files: impl Iterator<Item = (&'static str, &'a CompanionFile)>,
    sources: &SourceDiscovery,
    references: &mut References,
) {
    let mut readers = BTreeMap::new();
    for (host, file) in files {
        if !sources.is_literal_markdown(&file.authored) && markdown_source(sources, file, host) {
            let (_, hosts) = readers
                .entry(&file.authored)
                .or_insert_with(|| (file, Vec::new()));
            hosts.push(host);
        }
    }
    for (file, hosts) in readers.into_values() {
        if let Ok(bytes) = file.read_bytes() {
            add_markdown(&file.authored, &bytes, hosts, references);
        }
    }
}

fn add_markdown(path: &Path, bytes: &[u8], hosts: Vec<&'static str>, references: &mut References) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    let Ok((when, body)) = companion_header(path, text) else {
        return;
    };
    if let Some(when) = when {
        add_text(&when, &mut references.bodies);
    }
    add_text(body, &mut references.bodies);
    references.follow_fragments(body, hosts);
}
