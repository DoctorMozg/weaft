//! Heuristic lint over the raw template source: parameters that are declared but never
//! referenced. A warning.

use crate::companions::{self, CompanionContent};
use crate::compile::companion_header;
use crate::diag::Diagnostic;
use crate::ir::{Project, Unit};
use crate::lint::artifact_hosts;
use crate::pipeline::resolve::{Scope, resolve};
use std::collections::BTreeSet;
use weaft_hosts::rules;

pub fn check(project: &Project) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    // Concatenate every artifact body once; parameter references are project-wide. Singleton
    // config artifacts carry an empty body, so they contribute nothing (generic iteration).
    // In a collection the bodies and declarations of every unit count, so a parameter used only
    // by one plugin is not flagged, and one declared in several places is reported once. This
    // project-wide union is intentional (plan M5).
    let units = project.units();
    let mut all_bodies = String::new();
    for artifact in units.iter().flat_map(|unit| unit.artifacts()) {
        all_bodies.push_str(&artifact.body);
        all_bodies.push('\n');
    }
    for unit in &units {
        add_companion_sources(*unit, &mut all_bodies);
    }
    let declared: BTreeSet<&str> = units
        .iter()
        .flat_map(|unit| unit.info().parameters.keys())
        .map(String::as_str)
        .collect();

    for name in declared {
        if !references_param(&all_bodies, name) {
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

fn add_companion_sources(unit: Unit<'_>, bodies: &mut String) {
    let scope = Scope::for_unit(unit);
    for skill in unit.skills() {
        let eligible = artifact_hosts(unit, &skill.frontmatter.targets)
            .into_iter()
            .any(|host| {
                let resolved = resolve(skill, host, scope);
                host.supports_assets
                    && resolved.writes_file()
                    && !resolved.layout.merge
                    && resolved.layout.path_template.ends_with("/{name}/SKILL.md")
            });
        if !eligible {
            continue;
        }
        // The compile pass reports discovery and header errors with the owning host.
        let Ok(discovered) = companions::discover(skill, unit) else {
            continue;
        };
        for candidate in discovered.candidates {
            let CompanionContent::Markdown(bytes) = candidate.content else {
                continue;
            };
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            let Ok((when, body)) = companion_header(&candidate.source_path, text) else {
                continue;
            };
            if let Some(when) = when {
                bodies.push_str(&when);
                bodies.push('\n');
            }
            bodies.push_str(body);
            bodies.push('\n');
        }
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

        let found = check(&project);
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
