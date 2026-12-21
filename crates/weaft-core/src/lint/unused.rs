//! Heuristic lint over the raw template source: parameters that are declared but never
//! referenced. A warning.

use super::{Conditions, HostView, registered_host};
use crate::companions::{SourceDiscovery, markdown};
use crate::compile::companion_header;
use crate::diag::Diagnostic;
use crate::ir::{Project, Unit};
use crate::lint::{artifact_hosts, unit_hosts};
use crate::overrides;
use crate::pipeline::resolve::{Placement, Scope, resolve};
use crate::plugin::files::renders_markdown;
use crate::template_imports::fragment_closure;
use std::collections::BTreeSet;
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
    let mut all_bodies = String::new();
    for artifact in units.iter().flat_map(|unit| unit.artifacts()) {
        if let Some(when) = artifact.frontmatter.when.as_deref() {
            all_bodies.push_str(when);
            all_bodies.push('\n');
        }
        all_bodies.push_str(&artifact.body);
        all_bodies.push('\n');
    }
    for unit in &units {
        add_companion_sources(*unit, sources, (host_view, conditions), &mut all_bodies);
        add_plugin_sources(*unit, sources, (host_view, conditions), &mut all_bodies);
    }
    add_declared_fragments(project, &mut all_bodies);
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
        if !references_param(&all_bodies, name) && !selectors.contains(name) {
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

fn add_companion_sources(
    unit: Unit<'_>,
    sources: &SourceDiscovery,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
    bodies: &mut String,
) {
    let scope = Scope::for_unit(unit);
    for skill in unit.skills() {
        let Some(host) = artifact_hosts(unit, &skill.frontmatter.targets)
            .into_iter()
            .map(host_view)
            .find(|host| {
                let resolved = resolve(skill, host, scope);
                conditions.includes(skill, host)
                    && host.supports_assets
                    && resolved.writes_file()
                    && !resolved.layout.merge
                    && resolved.layout.path_template.ends_with("/{name}/SKILL.md")
            })
        else {
            continue;
        };
        // The compile pass reports discovery and header errors with the owning host.
        let Ok(discovered) = sources.companions(skill, unit, false) else {
            continue;
        };
        for (_, candidate) in discovered.variants.select(host.id) {
            let Some(candidate) = candidate.filter(|candidate| {
                candidate.is_markdown()
                    && !sources.is_variant(&candidate.file.authored, &candidate.file.target)
            }) else {
                continue;
            };
            let Ok(bytes) = candidate.read_bytes() else {
                continue;
            };
            add_markdown(&candidate.source_path, &bytes, bodies);
        }
    }
}

fn add_plugin_sources(
    unit: Unit<'_>,
    sources: &SourceDiscovery,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
    bodies: &mut String,
) {
    let Some(plugin) = unit.plugin else {
        return;
    };
    let host = unit_hosts(unit).into_iter().map(host_view).find(|host| {
        host.package.is_some_and(|spec| spec.plugin_files)
            && unit.artifacts().iter().any(|artifact| {
                let resolved = resolve(artifact, host, Scope::for_unit(unit));
                artifact.frontmatter.targets.supports(host.id)
                    && conditions.includes(artifact, host)
                    && !resolved.is_reference_file()
                    && matches!(resolved.placement, Placement::Package | Placement::Inline)
            })
    });
    let Some(host) = host else {
        return;
    };
    // Markdown has no variant families, so one eligible host covers all authored Markdown.
    let local = plugin
        .root_files
        .files
        .select(host.id)
        .filter(|(logical, _)| renders_markdown(logical));
    let shared = unit
        .shared_resources()
        .flat_map(|resource| resource.files.select(host.id))
        .filter(|(logical, _)| markdown(logical));
    for (_, source) in local.chain(shared) {
        let Some(file) = source.filter(|file| !sources.is_variant(&file.authored, &file.target))
        else {
            continue;
        };
        let Ok(bytes) = file.read_bytes() else {
            continue;
        };
        add_markdown(&file.authored, &bytes, bodies);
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
        bodies.push_str(&text);
        bodies.push('\n');
    }
}

fn add_markdown(path: &std::path::Path, bytes: &[u8], bodies: &mut String) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    let Ok((when, body)) = companion_header(path, text) else {
        return;
    };
    if let Some(when) = when {
        bodies.push_str(&when);
        bodies.push('\n');
    }
    bodies.push_str(body);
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
            std::path::Path::new("/tmp/unused-units"),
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
