//! Heuristic lint over the raw template source: parameters that are declared but never
//! referenced. A warning.
//!
//! Layers: `references` (text accumulator) -> `markdown` (companion and plugin files) -> this file.

mod markdown;
mod references;

use self::markdown::{add_companion_sources, add_plugin_sources};
use self::references::{References, add_declared_fragments, add_text};
use super::conditions::{Conditions, LintScope};
use super::hosts::{artifact_hosts, registered_host};
use crate::companions::SourceDiscovery;
use crate::diag::Diagnostic;
use crate::ir::{Project, Unit};
use crate::pipeline::overrides;
use crate::pipeline::resolve::{Scope, resolve};
use std::collections::BTreeSet;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

pub fn check(project: &Project, sources: &SourceDiscovery) -> Vec<Diagnostic> {
    let conditions = Conditions::evaluate(project, &registered_host, &|_| true);
    let lint = LintScope {
        host_view: &registered_host,
        conditions: &conditions,
    };
    check_with_scope(project, sources, lint)
}

pub(super) fn check_with_scope(
    project: &Project,
    sources: &SourceDiscovery,
    lint: LintScope<'_>,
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
        add_artifact_sources(*unit, lint, &mut references);
        add_companion_sources(*unit, sources, lint, &mut references);
        add_plugin_sources(*unit, sources, lint, &mut references);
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

fn add_artifact_sources(unit: Unit<'_>, lint: LintScope<'_>, references: &mut References) {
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
            .map(|host| lint.host(host))
            .filter(|host| {
                lint.includes(artifact, host) && resolve(artifact, host, scope).writes_file()
            })
            .map(|host| host.id);
        references.follow_fragments(&artifact.body, hosts);
    }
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
#[path = "unused_tests.rs"]
mod tests;
