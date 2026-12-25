//! Explain the tool restrictions each host keeps, and the limits of Claude Code's `readonly`
//! denylist.

use crate::diag::{Diagnostic, FieldPath};
use crate::ir::{Artifact, Unit};
use crate::lint::fields::{FieldPosition, authored_position, emits_at, is_set};
use crate::params::ParamValues;
use crate::pipeline::overrides::{self, AuthoredLeaf};
use weaft_hosts::capability::{
    CLAUDE_CODE, CLAUDE_NON_WRITING_TOOLS, CLAUDE_WRITE_TOOLS, FieldSource, KindCapabilities,
};
use weaft_hosts::rules::WLC004;
use yaml_serde::Value;

/// Describe the effective restrictions, including a valid top-level setting beside an unused override.
pub(super) fn restriction_help(artifact: &Artifact, cell: &KindCapabilities, key: &str) -> String {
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
pub(super) fn check_claude_readonly(
    unit: Unit<'_>,
    artifact: &Artifact,
    findings: &mut Vec<Diagnostic>,
) {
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
#[path = "restrictions_tests.rs"]
mod tests;
