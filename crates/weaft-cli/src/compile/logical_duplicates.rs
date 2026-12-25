//! Within-plugin duplicates, checked once per command before the host loop.

use std::collections::BTreeSet;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Project;
use weaft_hosts::rules;
use weaft_targets::Target;

/// Within-plugin logical duplicates checked once per command before the host loop, collections
/// only (decision 16): two artifacts sharing `(kind, frontmatter name)`, or a flat `skills/x.md`
/// shadowed by `skills/x/SKILL.md`. Untagged errors so `--plugin` never hides them.
pub(crate) fn logical_duplicates(
    project: &Project,
    targets: &[&dyn Target],
    overrides: &[(String, String)],
) -> Vec<Diagnostic> {
    let Some(collection) = &project.collection else {
        return Vec::new();
    };
    let mut diags = Vec::new();
    let hosts: Vec<_> = targets.iter().map(|t| t.capabilities()).collect();
    for plugin in &collection.plugins {
        let unit = weaft_core::ir::Unit {
            project,
            plugin: Some(plugin),
        };
        let mut reported = BTreeSet::new();
        for (_, artifact) in weaft_core::lint::required::duplicates(unit, &hosts, overrides) {
            if reported.insert((artifact.kind.index(), &artifact.frontmatter.name)) {
                diags.push(Diagnostic::error(
                    &rules::WLP015,
                    format!(
                        "plugin `{}` declares {} `{}` twice",
                        plugin.name,
                        artifact.kind.serde_name(),
                        artifact.frontmatter.name
                    ),
                ));
            }
        }
        for shadowed in &plugin.shadowed_skills {
            let stem = shadowed
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            diags.push(Diagnostic::error(
                &rules::WLP015,
                format!(
                    "plugin `{}` declares skill `{stem}` twice: \
                     `skills/{stem}.md` and `skills/{stem}/SKILL.md`",
                    plugin.name
                ),
            ));
        }
    }
    diags
}
