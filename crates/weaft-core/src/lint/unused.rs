//! Heuristic lint over the raw template source: parameters that are declared but never
//! referenced. A warning.

use super::{Conditions, HostView, registered_host};
use crate::companions::{
    SourceDiscovery, TemplateSelection, VariantInventory, declared_fragments, fragment_variants,
    markdown, variant_for_host, variant_path,
};
use crate::compile::{check_fragment_root, companion_header, fragment_files};
use crate::diag::Diagnostic;
use crate::fs::{CompanionFile, has_variant_marker};
use crate::ir::{Artifact, Project, Unit};
use crate::lint::{artifact_hosts, unit_hosts};
use crate::overrides;
use crate::parse::template_tags::{Blocks, literal_name, split_tag};
use crate::pipeline::resolve::{Placement, Scope, resolve};
use crate::plugin::files::renders_markdown;
use crate::template_imports::fragment_closure;
use minijinja::Environment;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

pub fn check(project: &Project, sources: &SourceDiscovery) -> Vec<Diagnostic> {
    let conditions = Conditions::evaluate(project, &registered_host, &|_| true);
    check_with_conditions(project, sources, &registered_host, &conditions)
}

pub(super) fn check_with_conditions(
    project: &Project,
    sources: &SourceDiscovery,
    host_view: HostView<'_>,
    conditions: &Conditions<'_>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    // Concatenate every artifact body once; parameter references are project-wide. Singleton
    // config artifacts carry an empty body, so they contribute nothing (generic iteration).
    // In a collection the bodies and declarations of every unit count, so a parameter used only
    // by one plugin is not flagged, and one declared in several places is reported once. This
    // project-wide union is intentional (plan M5).
    let units = project.units();
    let mut references = References::new(project);
    for unit in &units {
        add_artifact_sources(*unit, (host_view, conditions), &mut references);
        add_companion_sources(*unit, sources, (host_view, conditions), &mut references);
        add_plugin_sources(*unit, sources, (host_view, conditions), &mut references);
    }
    add_declared_fragments(project, &mut references.bodies);
    let declared: BTreeSet<&str> = units
        .iter()
        .flat_map(|unit| unit.info().parameters.keys())
        .map(String::as_str)
        .collect();
    // A valid `when.<param>` selector references its Boolean even while inactive (ADR-0031 §7).
    let selectors: BTreeSet<&str> = units
        .iter()
        .flat_map(|unit| {
            let declared = &unit.info().parameters;
            let scope = Scope::for_unit(*unit);
            unit.artifacts().iter().flat_map(move |artifact| {
                overrides::valid_selectors_in_scope(artifact, declared, scope)
            })
        })
        .collect();

    for name in declared {
        if !references_param(&references.bodies, name) && !selectors.contains(name) {
            out.push(
                Diagnostic::warning(
                    &rules::WLT002,
                    format!("parameter `{name}` is declared but never referenced"),
                )
                .with_help(format!(
                    "reference it as {{{{ params.{name} }}}} or remove it"
                )),
            );
        }
    }

    out
}

struct References {
    bodies: String,
    fragments: Option<FragmentReferences>,
}

impl References {
    fn new(project: &Project) -> Self {
        Self {
            bodies: String::new(),
            fragments: FragmentReferences::new(project),
        }
    }

    fn follow_fragments(&mut self, body: &str, hosts: impl IntoIterator<Item = &'static str>) {
        if let Some(fragments) = &mut self.fragments {
            for host in hosts {
                fragments.follow(body, host, &mut self.bodies);
            }
        }
    }
}

struct FragmentReferences {
    inventory: VariantInventory<PathBuf>,
    seen: BTreeSet<(&'static str, PathBuf)>,
    expressions: Environment<'static>,
}

impl FragmentReferences {
    fn new(project: &Project) -> Option<Self> {
        check_fragment_root(&project.root, project.is_collection()).ok()?;
        let inventory = fragment_variants(&project.root).ok()?;
        if !inventory
            .authored_members()
            .any(|path| path.file_name().is_some_and(has_variant_marker))
        {
            return None;
        }
        Some(Self {
            inventory,
            seen: BTreeSet::new(),
            expressions: Environment::new(),
        })
    }

    fn follow(&mut self, body: &str, host: &'static str, bodies: &mut String) {
        for block in Blocks::for_inventory(body) {
            let (tag, argument) = split_tag(&body[block]);
            if !matches!(tag, "include" | "import" | "from" | "extends") {
                continue;
            }
            let Some(name) = literal_name(&self.expressions, tag, argument) else {
                continue;
            };
            let Some(family) = self.inventory.family(Path::new(&name)) else {
                continue;
            };
            let Some(path) = variant_for_host(family, host) else {
                continue;
            };
            if !self.seen.insert((host, path.clone())) {
                continue;
            }
            let Ok(source) = std::fs::read_to_string(path) else {
                continue;
            };
            // Unvaried fragments can lead to variants without changing legacy lint findings.
            if family.keys().any(Option::is_some) {
                add_text(&source, bodies);
            }
            self.follow(&source, host, bodies);
        }
    }
}

fn add_artifact_sources(
    unit: Unit<'_>,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
    references: &mut References,
) {
    let scope = Scope::for_unit(unit);
    for artifact in unit.artifacts() {
        if let Some(when) = artifact.frontmatter.when.as_deref() {
            add_text(when, &mut references.bodies);
        }
        add_text(&artifact.body, &mut references.bodies);
        if references.fragments.is_none()
            || !matches!(
                artifact.kind,
                ArtifactKind::Skill | ArtifactKind::Subagent | ArtifactKind::Instruction
            )
        {
            continue;
        }
        let hosts = artifact_hosts(unit, &artifact.frontmatter.targets)
            .into_iter()
            .map(host_view)
            .filter(|host| {
                conditions.includes(artifact, host) && resolve(artifact, host, scope).writes_file()
            })
            .map(|host| host.id);
        references.follow_fragments(&artifact.body, hosts);
    }
}

fn add_companion_sources(
    unit: Unit<'_>,
    sources: &SourceDiscovery,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
    references: &mut References,
) {
    let scope = Scope::for_unit(unit);
    let reads = CompanionReads::new(unit, sources);
    for skill in unit.skills() {
        let hosts: Vec<_> = artifact_hosts(unit, &skill.frontmatter.targets)
            .into_iter()
            .map(host_view)
            .filter(|host| {
                let resolved = resolve(skill, host, scope);
                conditions.includes(skill, host)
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
        let mut pending = vec![skill.body.clone()];
        pending.push(self.declared.join("\n"));
        if let Ok(discovered) = self.sources.companions(skill, self.unit, false) {
            let companions = discovered.variants.authored_members().map(|c| &c.file);
            pending.extend(
                companions
                    .chain(&discovered.include_only_markdown)
                    .filter(|file| markdown(&file.authored))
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

fn add_plugin_sources(
    unit: Unit<'_>,
    sources: &SourceDiscovery,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
    references: &mut References,
) {
    let Some(plugin) = unit.plugin else {
        return;
    };
    let hosts = unit_hosts(unit).into_iter().map(host_view).filter(|host| {
        host.package.is_some_and(|spec| spec.plugin_files)
            && unit.artifacts().iter().any(|artifact| {
                let resolved = resolve(artifact, host, Scope::for_unit(unit));
                artifact.frontmatter.targets.supports(host.id)
                    && conditions.includes(artifact, host)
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
        if markdown_source(sources, file, host) {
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

/// Declared fragments render into every body, so their closure counts as referencing code.
fn add_declared_fragments(project: &Project, bodies: &mut String) {
    // load_project rejects closure errors.
    let Ok(closure) = fragment_closure(&project.root, &project.info.template_imports) else {
        return;
    };
    for (_, path) in closure {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        add_text(&text, bodies);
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

fn add_text(text: &str, bodies: &mut String) {
    bodies.push_str(text);
    bodies.push('\n');
}

/// Does the source reference `params.<name>` (allowing whitespace after `params.`)?
fn references_param(src: &str, name: &str) -> bool {
    let needle = format!("params.{name}");
    src.match_indices(&needle).any(|(idx, _)| {
        // Ensure the match isn't a prefix of a longer identifier (params.foo vs foobar).
        let after = idx + needle.len();
        src[after..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_')
    })
}

#[cfg(test)]
mod conditional_reference_tests {
    use super::check;
    use crate::companions::SourceDiscovery;
    use crate::plugin::test_support::Tree;
    use weaft_hosts::rules::WLT002;

    const PLUGIN: &str = "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\n";

    fn unused(tree: &Tree) -> Vec<String> {
        let project = tree.load().expect("fixture loads");
        check(&project, &SourceDiscovery::new(&project))
            .into_iter()
            .filter(|d| d.rule() == &WLT002)
            .map(|d| d.message)
            .collect()
    }

    fn agent(tree: &Tree, plugin: &str, name: &str, targets: &str) {
        tree.file(
            &format!("plugins/{plugin}/agents/{name}.md"),
            &format!(
                "---\nname: {name}\ndescription: About {name}.\n{targets}---\nNo parameters here.\n"
            ),
        );
    }

    #[test]
    fn a_false_default_selector_counts_and_a_shared_unused_neighbor_is_reported_once() {
        let tree = Tree::collection("conditional-reference", "targets: {supported: [codex]}\n");
        tree.file(
            "plugins/alpha/plugin.yaml",
            &format!(
                "{PLUGIN}parameters:\n  fast: {{type: bool, default: false}}\n  idle: {{type: bool}}\n"
            ),
        );
        tree.file(
            "plugins/beta/plugin.yaml",
            &format!("{PLUGIN}parameters:\n  idle: {{type: bool, default: true}}\n"),
        );
        agent(
            &tree,
            "alpha",
            "reviewer",
            "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n",
        );
        agent(&tree, "beta", "helper", "");

        assert_eq!(
            unused(&tree),
            ["parameter `idle` is declared but never referenced"]
        );
    }

    #[test]
    fn invalid_selector_lookalikes_are_not_references() {
        let tree = Tree::collection("conditional-lookalike", "targets: {supported: [codex]}\n");
        tree.file(
            "plugins/alpha/plugin.yaml",
            &format!(
                "{PLUGIN}parameters:\n  fast: {{type: bool, default: true}}\n  tone: {{type: string, default: calm}}\n  scalar_branch: {{type: bool, default: true}}\n  listed: {{type: bool, default: true}}\n"
            ),
        );
        tree.file(
            "plugins/beta/plugin.yaml",
            &format!("{PLUGIN}parameters:\n  beta_only: {{type: bool, default: true}}\n"),
        );
        agent(
            &tree,
            "alpha",
            "reviewer",
            "targets:\n  codex:\n    fast: true\n    when:\n      tone: {model: gpt-6.2-sol}\n      beta_only: {model: gpt-6.1-terra}\n",
        );
        agent(
            &tree,
            "alpha",
            "scalar",
            "targets:\n  codex:\n    when:\n      scalar_branch: gpt-6.2-sol\n",
        );
        agent(
            &tree,
            "alpha",
            "listed",
            "targets:\n  codex:\n    when: [listed]\n",
        );
        agent(&tree, "beta", "helper", "");

        assert_eq!(
            unused(&tree),
            [
                "parameter `beta_only` is declared but never referenced",
                "parameter `fast` is declared but never referenced",
                "parameter `listed` is declared but never referenced",
                "parameter `scalar_branch` is declared but never referenced",
                "parameter `tone` is declared but never referenced",
            ]
        );
    }

    #[test]
    fn rejected_branches_and_unregistered_hosts_are_not_references() {
        let tree = Tree::collection("conditional-rejected", "targets: {supported: [codex]}\n");
        tree.file(
            "plugins/alpha/plugin.yaml",
            &format!(
                "{PLUGIN}parameters:\n  shaped: {{type: bool, default: false}}\n  misspelled: {{type: bool, default: false}}\n  kept: {{type: bool, default: false}}\n"
            ),
        );
        agent(
            &tree,
            "alpha",
            "reviewer",
            "targets:\n  codex:\n    when:\n      shaped: {model: [not-a-string]}\n      kept: {model: gpt-6.2-sol}\n  curzor:\n    when:\n      misspelled: {model: gpt-6.2-sol}\n",
        );

        assert_eq!(
            unused(&tree),
            [
                "parameter `misspelled` is declared but never referenced",
                "parameter `shaped` is declared but never referenced",
            ]
        );
    }

    #[test]
    fn selected_markdown_variants_count_in_skill_and_package_sources() {
        let tree = Tree::collection(
            "variant-parameter-references",
            concat!(
                "targets: {supported: [claude-code, codex]}\n",
                "parameters:\n",
                "  companion: {type: bool}\n",
                "  included: {type: bool}\n",
                "  inactive: {type: bool}\n",
                "  reference: {type: bool}\n",
                "  readme: {type: bool}\n",
                "  unrelated: {type: bool}\n",
            ),
        );
        tree.file("plugins/alpha/plugin.yaml", PLUGIN)
            .file(
                "plugins/alpha/skills/example/SKILL.md",
                "---\nname: example\ndescription: Skill.\n---\n{% include 'body.md' %}\n",
            )
            .file("plugins/alpha/skills/example/body.md", "Fallback.\n")
            .file(
                "plugins/alpha/skills/example/body##codex.md",
                "{{ params.included }}\n",
            )
            .file(
                "plugins/alpha/skills/example/guide##codex.md",
                "{{ params.companion }}\n",
            )
            .file(
                "plugins/alpha/skills/example/guide##antigravity.md",
                "{{ params.inactive }}\n",
            )
            .file("plugins/alpha/references/guide.md", "Fallback.\n")
            .file(
                "plugins/alpha/references/guide##codex.md",
                "{{ params.reference }}\n",
            )
            .file("plugins/alpha/README.md.j2", "Fallback.\n")
            .file("plugins/alpha/README.md##codex.j2", "{{ params.readme }}\n")
            .file("fragments/unrelated##codex.j2", "{{ params.unrelated }}\n");

        assert_eq!(
            unused(&tree),
            [
                "parameter `inactive` is declared but never referenced",
                "parameter `unrelated` is declared but never referenced",
            ]
        );
    }

    #[test]
    fn ordinary_fragment_dependencies_count_only_selected_variants() {
        let tree = Tree::new(
            "fragment-variant-parameter-references",
            concat!(
                "targets: {supported: [codex]}\n",
                "parameters:\n",
                "  fallback: {type: bool}\n",
                "  legacy: {type: bool}\n",
                "  selected: {type: bool}\n",
            ),
        );
        tree.file(
            "skills/example.md",
            "---\nname: example\ndescription: Skill.\n---\n{% include 'fragments/wrapper.j2' %}\n",
        )
        .file(
            "fragments/wrapper.j2",
            "{{ params.legacy }} {% include 'fragments/body.j2' %}\n",
        )
        .file("fragments/body.j2", "{{ params.fallback }}\n")
        .file("fragments/body##codex.j2", "{{ params.selected }}\n");

        assert_eq!(
            unused(&tree),
            [
                "parameter `fallback` is declared but never referenced",
                "parameter `legacy` is declared but never referenced",
            ]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_param_reference() {
        assert!(references_param("run {{ params.cmd }}", "cmd"));
        assert!(!references_param("run {{ params.cmdline }}", "cmd"));
        assert!(!references_param("no refs here", "cmd"));
    }

    #[test]
    fn unused_param_counts_all_units() {
        use crate::ir::Parameter;
        use crate::plugin::test_support::{collection_project, prose};
        use weaft_hosts::kind::ArtifactKind;
        let mut project = collection_project(
            Path::new("/tmp/unused-units"),
            &[
                (
                    "alpha",
                    vec![prose(ArtifactKind::Skill, "a", "", "No params.")],
                ),
                (
                    "beta",
                    vec![prose(ArtifactKind::Skill, "b", "", "{{ params.tone }}")],
                ),
            ],
        );
        let param = || Parameter::String {
            default: None,
            description: None,
        };
        project.info.parameters.insert("tone".into(), param());
        project.info.parameters.insert("idle".into(), param());
        let plugins = &mut project.collection.as_mut().unwrap().plugins;
        for plugin in plugins.iter_mut() {
            plugin.info.parameters = project.info.parameters.clone();
        }
        plugins[0]
            .info
            .parameters
            .insert("alpha_only".into(), param());

        let found = check(&project, &SourceDiscovery::new(&project));
        let names: Vec<&str> = found.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            names,
            [
                "parameter `alpha_only` is declared but never referenced",
                "parameter `idle` is declared but never referenced",
            ]
        );
    }
}
