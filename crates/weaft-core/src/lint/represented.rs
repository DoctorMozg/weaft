//! Check whether each target preserves the project's authored frontmatter.

use super::unknown_field::edit_distance;
use super::{
    Conditions, FieldPosition, HostView, artifact_hosts, authored_position, is_set, known_fields,
    top_level_known,
};
use crate::diag::{Diagnostic, FieldPath};
use crate::ir::{Artifact, Unit};
use crate::params::ParamValues;
use crate::pipeline::overrides::{self, AuthoredLeaf};
use crate::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use crate::profiles;
use std::collections::BTreeSet;
use std::path::Path;
use weaft_hosts::capability::{
    self, CLAUDE_CODE, CLAUDE_NON_WRITING_TOOLS, CLAUDE_WRITE_TOOLS, FieldSource, HostCapabilities,
    KindCapabilities,
};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLC003, WLC004, WLC005};
use weaft_hosts::serfmt::SerFormat;
use yaml_serde::Value;

/// Top-level fields that one host reads; other hosts never report them (ADR-0035).
const SCOPED_FIELDS: &[(ArtifactKind, &str)] = &[(ArtifactKind::Subagent, "main_agent")];

/// Check the fields read by each effective host and the limits of Claude Code's denylist.
pub(super) fn check_artifact_for_hosts(
    unit: Unit<'_>,
    artifact: &Artifact,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
    includes: impl Fn(&HostCapabilities) -> bool,
) -> Vec<Diagnostic> {
    let mut findings = Vec::new();
    let scope = Scope::for_unit(unit);
    let known = known_fields(artifact.kind);
    if !known.is_empty() {
        let top_level = top_level_known(artifact.kind);
        for host in artifact_hosts(unit, &artifact.frontmatter.targets)
            .into_iter()
            .map(host_view)
            .filter(|host| includes(host) && conditions.includes(artifact, host))
        {
            let resolved = resolve(artifact, host, scope);
            if !matches!(
                resolved.placement,
                Placement::Project | Placement::Package | Placement::Inline
            ) || resolved.layout.merge
                || resolved.cell.format == SerFormat::Json
            {
                continue;
            }
            findings.extend(folded_role_description_finding(unit, artifact, &resolved));
            check_host_fields(
                artifact,
                (host, resolved.cell),
                &top_level,
                &unit.project.root,
                &mut findings,
            );
            if host.id == CLAUDE_CODE.id && artifact.kind == ArtifactKind::Subagent {
                check_claude_readonly(unit, artifact, &mut findings);
            }
        }
    }
    check_override_leaves(
        unit,
        artifact,
        &known,
        &mut findings,
        (host_view, conditions),
    );
    check_scoped_fields(unit, artifact, &mut findings, (host_view, conditions));
    findings
}

/// Check top-level fields against one host's cell.
fn check_host_fields(
    artifact: &Artifact,
    (host, cell): (&HostCapabilities, &KindCapabilities),
    known: &BTreeSet<&str>,
    root: &Path,
    findings: &mut Vec<Diagnostic>,
) {
    for (key, value) in &artifact.frontmatter.fields {
        let key = key.as_str();
        if !known.contains(key)
            || !is_set(value)
            || SCOPED_FIELDS.contains(&(artifact.kind, key))
            || emits_at(cell, FieldPosition::TopLevel, key)
            || (artifact.kind == ArtifactKind::Subagent && profiles::PROFILE_FIELDS.contains(&key))
            || (key == "model" && profiles::opted_in(artifact))
            || (host.id == "pi"
                && host.agent_supports_tools
                && artifact.kind == ArtifactKind::Subagent
                && key == "readonly")
            || cell.omitted_on_purpose.iter().any(|field| field.key == key)
        {
            continue;
        }
        let mut finding = Diagnostic::warning(
            &WLC003,
            format!(
                "weaft does not emit the authored `{key}` field for `{}`",
                host.id
            ),
        )
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_field(Some(host.id), key)
        .with_leaf(FieldPath::top_level(key))
        .with_source_identity(&artifact.source_path, root);

        if artifact.kind == ArtifactKind::Subagent && matches!(key, "readonly" | "tools") {
            finding = finding.with_help(restriction_help(artifact, cell, key));
        }
        findings.push(finding);
    }
}

/// Report every authored override leaf, active or not, that its host's scoped cell does not read
/// at the override position (ADR-0032 D6). Malformed branches leave sibling advisories intact.
fn check_override_leaves(
    unit: Unit<'_>,
    artifact: &Artifact,
    known: &BTreeSet<&str>,
    findings: &mut Vec<Diagnostic>,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
) {
    let scope = Scope::for_unit(unit);
    let declared = &unit.info().parameters;
    for id in artifact.frontmatter.targets.overrides.keys() {
        let Some(host) = unit.info().targets.host(id) else {
            continue;
        };
        let host = host_view(host);
        if !conditions.includes(artifact, host) {
            continue;
        }
        let resolved = resolve(artifact, host, scope);
        let field_mapped = matches!(
            resolved.placement,
            Placement::Project | Placement::Package | Placement::Inline
        );
        let reads_mapped = overrides::reads_mapped_overrides(artifact.kind, &resolved);
        for leaf in overrides::structurally_valid_leaves(artifact, host.id, declared) {
            let role_description = resolved.is_reference_file() && leaf.key == "description";
            if !role_description
                && ((field_mapped
                    && reads_mapped
                    && reads_override(resolved.cell, host.id, &leaf.key))
                    || resolved
                        .cell
                        .omitted_on_purpose
                        .iter()
                        .any(|field| field.key == leaf.key))
            {
                continue;
            }
            let finding = unread_override(artifact, &resolved, &leaf, known, reads_mapped)
                .with_project_source(&artifact.source_path, &unit.project.root);
            findings.push(finding);
        }
    }
}

/// Top-level description unused by a body-only package role.
fn folded_role_description_finding(
    unit: Unit<'_>,
    artifact: &Artifact,
    resolved: &Resolved<'_>,
) -> Option<Diagnostic> {
    if !resolved.is_reference_file() || artifact.frontmatter.description.trim().is_empty() {
        return None;
    }
    let host = resolved.host_id;
    Some(
        Diagnostic::warning(
            &WLC003,
            format!("weaft does not emit the authored `description` field for `{host}`"),
        )
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_field(Some(host), "description")
        .with_leaf(FieldPath::top_level("description"))
        .with_source_identity(&artifact.source_path, &unit.project.root)
        .with_plugin(unit.plugin_name()),
    )
}

/// A WLC003 for a key known elsewhere in the registry, else a WLC005 with migration help.
fn unread_override(
    artifact: &Artifact,
    resolved: &Resolved<'_>,
    leaf: &AuthoredLeaf,
    known: &BTreeSet<&str>,
    reads_mapped: bool,
) -> Diagnostic {
    let host = resolved.host_id;
    let cell = resolved.cell;
    let key = leaf.key.as_str();
    let path = leaf.field_path();
    let mut finding = if known.contains(key) {
        let finding = Diagnostic::warning(
            &WLC003,
            format!("weaft does not emit the authored `{path}` field for `{host}`"),
        );
        if artifact.kind == ArtifactKind::Subagent && matches!(key, "readonly" | "tools") {
            finding.with_help(restriction_help(artifact, cell, key))
        } else {
            finding
        }
    } else {
        let finding = Diagnostic::warning(&WLC005, format!("unknown field `{path}`"));
        match reads_mapped
            .then(|| override_help(cell, host, key))
            .flatten()
        {
            Some(help) => finding.with_help(help),
            None => finding,
        }
    };
    finding = finding
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_host(host)
        .with_field(Some(host), key)
        .with_leaf(path);
    finding
}

/// Name the canonical key for a native-cased key, else the closest key the host reads there.
fn override_help(cell: &KindCapabilities, host: &str, key: &str) -> Option<String> {
    if let Some(rule) = cell.field_map.0.iter().find(|rule| {
        rule.emitted == Some(key)
            && rule.canonical.key() != key
            && authored_position(rule).is_some()
    }) {
        return Some(format!(
            "`{host}` reads `{}` and emits it as `{key}`.",
            rule.canonical.key()
        ));
    }
    override_keys(cell, host)
        .filter_map(|candidate| edit_distance(key, candidate).map(|distance| (distance, candidate)))
        .min()
        .map(|(_, candidate)| format!("Did you mean `{candidate}`?"))
}

/// The keys a cell reads at the override position: override rows and override-first rows.
fn override_keys<'a>(
    cell: &'a KindCapabilities,
    host: &'a str,
) -> impl Iterator<Item = &'static str> + 'a {
    cell.field_map
        .0
        .iter()
        .filter(|rule| rule.emitted.is_some())
        .filter_map(move |rule| match rule.canonical {
            FieldSource::TargetOverride(key) => Some(key),
            source if capability::reads_override_first(host, cell.kind, source.key()) => {
                Some(source.key())
            },
            _ => None,
        })
}

fn reads_override(cell: &KindCapabilities, host: &str, key: &str) -> bool {
    override_keys(cell, host).any(|read| read == key)
}

/// A scoped field whose only readers are excluded everywhere the artifact could emit gets one
/// WLC003 per reader; an eligible reader, even an unselected one, keeps it silent.
fn check_scoped_fields(
    unit: Unit<'_>,
    artifact: &Artifact,
    findings: &mut Vec<Diagnostic>,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
) {
    let scope = Scope::for_unit(unit);
    let hosts = artifact_hosts(unit, &artifact.frontmatter.targets);
    if artifact.frontmatter.when.is_some()
        && !hosts
            .iter()
            .copied()
            .map(host_view)
            .any(|host| conditions.includes(artifact, host))
    {
        return;
    }
    for &(kind, key) in SCOPED_FIELDS {
        if artifact.kind != kind || !artifact.frontmatter.fields.contains_key(key) {
            continue;
        }
        let readers: Vec<&'static str> = capability::all()
            .iter()
            .filter(|host| emits_at(host.kinds.get(kind), FieldPosition::TopLevel, key))
            .map(|host| host.id)
            .collect();
        let eligible = hosts
            .iter()
            .copied()
            .map(host_view)
            .filter(|host| conditions.includes(artifact, host))
            .any(|host| {
                readers.contains(&host.id)
                    && matches!(
                        resolve(artifact, host, scope).placement,
                        Placement::Project | Placement::Package | Placement::Inline
                    )
            });
        if eligible {
            continue;
        }
        for reader in readers {
            findings.push(
                Diagnostic::warning(
                    &WLC003,
                    format!(
                        "weaft does not emit the authored `{key}` field: only `{reader}` reads it, and no `{reader}` placement compiles this {}",
                        kind.serde_name()
                    ),
                )
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_host(reader)
                .with_field(Some(reader), key)
                .with_leaf(FieldPath::top_level(key))
                .with_project_source(&artifact.source_path, &unit.project.root),
            );
        }
    }
}

/// A mapping preserves an authored field only at the position the host actually reads.
fn emits_at(cell: &KindCapabilities, position: FieldPosition, key: &str) -> bool {
    cell.field_map
        .0
        .iter()
        .any(|rule| rule.canonical.key() == key && authored_position(rule) == Some(position))
}

/// Describe the effective restrictions, including a valid top-level setting beside an unused override.
fn restriction_help(artifact: &Artifact, cell: &KindCapabilities, key: &str) -> String {
    let fields = &artifact.frontmatter.fields;
    let top_level_tools = fields.get("tools").filter(|value| !value.is_null());
    let tools = match (
        top_level_tools.is_some_and(is_set),
        emits_at(cell, FieldPosition::TopLevel, "tools"),
    ) {
        (true, true) => "The host keeps the top-level tool allowlist.",
        (true, false) => {
            "The host uses its default tools. The authored tool allowlist is not enforced."
        },
        (false, true) if top_level_tools.is_some() => "The host uses its top-level tools setting.",
        (false, _) if key == "tools" => {
            "The host uses its default tools. The authored tool allowlist is not enforced."
        },
        (false, _) => "The host uses its default tools.",
    };
    let readonly = if fields.get("readonly").and_then(Value::as_bool) == Some(true) {
        if cell.field_map.0.iter().any(|rule| {
            authored_position(rule) == Some(FieldPosition::TopLevel)
                && matches!(
                    rule.canonical,
                    FieldSource::TopLevelFlag {
                        key: "readonly",
                        ..
                    }
                )
        }) {
            " The top-level read-only setting denies known write tools."
        } else if emits_at(cell, FieldPosition::TopLevel, "readonly") {
            " Read-only mode remains active."
        } else {
            " The read-only restriction is not enforced."
        }
    } else if key == "readonly" {
        " The authored read-only restriction is not enforced."
    } else {
        ""
    };
    format!("{tools}{readonly}")
}

/// Claude Code's denylist removes known write tools while leaving unclassified tools available.
/// Each tool list a parameter selection can reach is checked at its authored path.
fn check_claude_readonly(unit: Unit<'_>, artifact: &Artifact, findings: &mut Vec<Diagnostic>) {
    let fields = &artifact.frontmatter.fields;
    if fields.get("readonly").and_then(Value::as_bool) != Some(true) {
        return;
    }
    // An invalid block is a WLC016 error that withholds the host.
    let Ok(view) = overrides::select(
        artifact,
        CLAUDE_CODE.id,
        &unit.info().parameters,
        &ParamValues::new(),
    ) else {
        return;
    };
    let host_lists: Vec<&AuthoredLeaf> = view
        .leaves()
        .iter()
        .filter(|leaf| leaf.key == "tools")
        .collect();
    let direct = host_lists.iter().any(|leaf| leaf.param.is_none());
    let top_level = fields.get("tools").filter(|value| !value.is_null());

    let finding = |detail| {
        Diagnostic::warning(&WLC004, detail)
            .with_artifact(artifact.kind, &artifact.frontmatter.name)
            .with_field(Some(CLAUDE_CODE.id), "readonly")
    };
    // With every condition false, the direct list wins, then the top-level one, then host defaults.
    let mut lists = Vec::new();
    if !direct {
        match top_level {
            Some(tools) => lists.push((FieldPath::top_level("tools"), tools)),
            None => findings.push(finding(
                "`claude-code` applies `readonly` to known write tools only. Without an explicit `tools` list, other default tools may still write.".to_owned(),
            )),
        }
    }
    for leaf in host_lists {
        let path = FieldPath::override_leaf(CLAUDE_CODE.id, leaf.param.as_deref(), &leaf.key);
        lists.push((path, &leaf.value));
    }

    for (path, tools) in lists {
        if let Some(tools) = tools.as_sequence() {
            findings.extend(denylist_gaps(&path, tools).into_iter().map(|detail| {
                finding(detail)
                    .with_host(CLAUDE_CODE.id)
                    .with_project_source(&artifact.source_path, &unit.project.root)
            }));
        }
    }
}

/// What the write-tool denylist does to one explicit list: removed tools, then unclassified ones.
fn denylist_gaps(path: &FieldPath, tools: &[Value]) -> Vec<String> {
    let mut gaps = Vec::new();
    let from = format!(" from `{path}`");
    let (removed, remaining): (Vec<_>, Vec<_>) = tools
        .iter()
        .filter_map(Value::as_str)
        .partition(|tool| CLAUDE_WRITE_TOOLS.items.contains(tool));
    if !removed.is_empty() {
        let launch = if removed.len() == tools.len() {
            " No tools remain. Claude Code may refuse to launch the subagent."
        } else {
            ""
        };
        gaps.push(format!(
            "`claude-code` removes {}{from} because `readonly` is true.{launch}",
            removed.join(", "),
        ));
    }

    let unclassified: Vec<_> = remaining
        .into_iter()
        .filter(|tool| !CLAUDE_NON_WRITING_TOOLS.items.contains(tool))
        .collect();
    if !unclassified.is_empty() {
        gaps.push(format!(
            "`claude-code` leaves these tools{from} available with `readonly`: {}. These tools may still write.",
            unclassified.join(", "),
        ));
    }
    gaps
}

#[cfg(test)]
#[path = "represented_tests.rs"]
mod tests;
