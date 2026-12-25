//! Plugin-collection lint advisories (`WLP010`, `WLP011`) and sibling bare-reference checks
//! (`WLP003`).

use crate::diag::Diagnostic;
use crate::ir::{Artifact, Project, Unit};
use crate::plugin::discover::is_plugin_dir;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLP003, WLP010, WLP011};

/// Run plugin-collection lint advisories and per-plugin bare-reference checks.
pub fn check(project: &Project) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if project.is_collection() && project.info.plugin.is_some() {
        // Q3 ADR-0010: severity is Warning by policy; bump to Error requires a new ADR
        diags.push(Diagnostic::warning(
            &WLP010,
            "weaft.yaml declares `plugin:` alongside `plugins_dir:`; collection plugins ignore \
             the root `plugin:` identity",
        ));
    }
    diags.extend(missing_plugins_dir(project));
    for unit in project.units() {
        diags.extend(bare_references(unit));
    }
    diags
}

/// Hint for flat projects that have no root kind folders yet contain a `<d>/<p>/` plugin layout
/// (ADR-0012 item 1).
pub(crate) fn missing_plugins_dir(project: &Project) -> Vec<Diagnostic> {
    if project.is_collection() || has_root_kind_folder(&project.root) {
        return Vec::new();
    }
    let mut diags = Vec::new();
    for dir in direct_subdirs(&project.root) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name == "fragments" || name == "assets" {
            continue;
        }
        if direct_subdirs(&dir)
            .iter()
            .any(|child| is_plugin_dir(child))
        {
            diags.push(
                Diagnostic::warning(
                    &WLP011,
                    format!(
                        "`{name}/` contains plugin directories, but `weaft.yaml` does not set \
                         `plugins_dir:`"
                    ),
                )
                .with_help(format!("set `plugins_dir: {name}`")),
            );
        }
    }
    diags
}

fn has_root_kind_folder(root: &std::path::Path) -> bool {
    ArtifactKind::all().iter().any(|kind| {
        ArtifactKind::from_folder(kind.as_str()) == Some(*kind) && root.join(kind.as_str()).is_dir()
    })
}

fn direct_subdirs(dir: &std::path::Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs
}

/// Scan prose artifacts of a plugin unit for bare references (`/n`, `@n`, `subagent_type: n`) to
/// sibling artifacts of the same plugin.
fn bare_references(unit: Unit<'_>) -> Vec<Diagnostic> {
    let Some(plugin) = unit.plugin_name() else {
        return Vec::new();
    };
    let prose: Vec<(usize, &Artifact)> = unit
        .artifacts()
        .iter()
        .enumerate()
        .filter(|(_, a)| ArtifactKind::from_folder(a.kind.as_str()) == Some(a.kind))
        .collect();
    let mut diags = Vec::new();
    for &(idx, artifact) in &prose {
        let siblings: BTreeSet<&str> = prose
            .iter()
            .filter(|&&(other_idx, _)| other_idx != idx)
            .map(|(_, other)| other.frontmatter.name.as_str())
            .filter(|name| !name.is_empty())
            .collect();
        for name in siblings {
            for form in find_bare_forms(&artifact.body, name) {
                diags.push(
                    Diagnostic::warning(
                        &WLP003,
                        format!(
                            "{} `{}` in plugin `{plugin}` references `{name}` as `{form}`; inside \
                             a namespaced package it needs a qualified name",
                            artifact.kind.serde_name(),
                            artifact.frontmatter.name,
                        ),
                    )
                    .with_help(format!(
                        "qualify it per host, e.g. `/{plugin}:{name}` on Claude Code"
                    ))
                    .with_artifact(artifact.kind, &artifact.frontmatter.name)
                    .with_plugin(Some(plugin)),
                );
            }
        }
    }
    diags
}

const SUBAGENT_PREFIX: &str = "subagent_type:";

/// Find all bare-reference forms (`/n`, `@n`, `subagent_type: [quote]n`) for `name` in `body`,
/// returned in source-position order.
fn find_bare_forms<'a>(body: &'a str, name: &str) -> Vec<&'a str> {
    let mut hits: Vec<(usize, &'a str)> = Vec::new();
    let bytes = body.as_bytes();

    for (idx, ch) in body.char_indices() {
        if ch != '/' && ch != '@' {
            continue;
        }
        if idx > 0 {
            let prev = body[..idx].chars().next_back().unwrap();
            if !is_sigil_left_boundary(prev) {
                continue;
            }
        }
        let rest = &body[idx + 1..];
        if rest.starts_with(name) && is_right_boundary(&rest[name.len()..]) {
            hits.push((idx, &body[idx..idx + 1 + name.len()]));
        }
    }

    for (idx, _) in body.match_indices(SUBAGENT_PREFIX) {
        if idx > 0 {
            let prev = body[..idx].chars().next_back().unwrap();
            if prev.is_ascii_alphanumeric() || prev == '_' {
                continue;
            }
        }
        let mut cursor = idx + SUBAGENT_PREFIX.len();
        let ws = bytes[cursor..]
            .iter()
            .take_while(|b| **b == b' ' || **b == b'\t')
            .count();
        cursor += ws;
        let quote = match bytes.get(cursor).copied() {
            Some(q @ (b'"' | b'\'')) => {
                cursor += 1;
                Some(q)
            },
            _ => None,
        };
        if !body[cursor..].starts_with(name) {
            continue;
        }
        cursor += name.len();
        if let Some(q) = quote {
            if bytes.get(cursor).copied() != Some(q) {
                continue;
            }
            cursor += 1;
            if !is_right_boundary(&body[cursor..]) {
                continue;
            }
        } else if !is_right_boundary(&body[cursor..]) {
            continue;
        }
        hits.push((idx, &body[idx..cursor]));
    }

    hits.sort_by_key(|&(pos, _)| pos);
    hits.into_iter().map(|(_, form)| form).collect()
}

fn is_sigil_left_boundary(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | '`' | '"' | '\'')
}

/// The character after `n` must not be in `[A-Za-z0-9_:/-]`, and `.` counts as a boundary only
/// when not followed by `[A-Za-z0-9]`.
fn is_right_boundary(after: &str) -> bool {
    let mut chars = after.chars();
    match chars.next() {
        Some('a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' | ':' | '/') => false,
        Some('.') => !matches!(chars.next(), Some('a'..='z' | 'A'..='Z' | '0'..='9')),
        None | Some(_) => true,
    }
}

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;
