//! Legacy Claude Code skill activation candidates for cross-host guard checks (ADR-0049).
//!
//! Lives beside override selection so known-false `when.<param>` branches are excluded with the
//! exact same ADR-0031 selector resolution as `overrides::select`.

use super::selection::{AuthoredLeaf, Selection};
use super::selector_value;
use crate::ir::{Artifact, Parameter};
use crate::params::ParamValues;
use std::collections::{BTreeMap, BTreeSet};
use weaft_hosts::capability::CLAUDE_CODE;
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::Value;

/// Classification of one Claude skill activation guard candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationStatus {
    /// Restrictive Boolean (`disable_model_invocation: true` or `user_invocable: false`).
    Restrictive,
    /// Nonrestrictive Boolean or explicit `null`.
    NonRestrictive,
    /// Invalid type, conflicting aliases, or competing active branches.
    Invalid(&'static str),
}

/// One resolved (or unresolved-but-identifiable) Claude activation guard candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeActivationCandidate {
    /// Authored path, such as `targets.claude-code.disable_model_invocation` or
    /// `targets.claude-code.when.live.disable_model_invocation`.
    pub path: String,
    pub status: ActivationStatus,
    /// True only when Claude reads this exact spelling without branch conflict or uncertainty.
    pub read_by_claude: bool,
}

/// Selected Claude activation candidates for one skill artifact.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaudeActivationCandidates {
    pub disable_model_invocation: Option<ClaudeActivationCandidate>,
    pub user_invocable: Option<ClaudeActivationCandidate>,
}

/// Inspect `artifact`'s `targets.claude-code` block for the two activation guards, reusing
/// ADR-0031 selector resolution to drop known-false `when` branches.
#[must_use]
pub fn select_claude_activation_candidates(
    artifact: &Artifact,
    declared: &BTreeMap<String, Parameter>,
    params: &ParamValues,
    unresolved: &BTreeSet<String>,
) -> ClaudeActivationCandidates {
    if artifact.kind != ArtifactKind::Skill {
        return ClaudeActivationCandidates::default();
    }
    let selected_bool = |name: &str| selector_value(name, declared, params, unresolved);
    let Some(selection) = Selection::read_block(artifact, CLAUDE_CODE.id, declared, &selected_bool)
    else {
        return ClaudeActivationCandidates::default();
    };
    ClaudeActivationCandidates {
        disable_model_invocation: resolve_guard(
            &selection,
            "disable_model_invocation",
            "disable-model-invocation",
            true,
            &selected_bool,
        ),
        user_invocable: resolve_guard(
            &selection,
            "user_invocable",
            "user-invocable",
            false,
            &selected_bool,
        ),
    }
}

fn classify_bool(value: &Value, restrictive_bool: bool) -> ActivationStatus {
    match value {
        Value::Bool(b) if *b == restrictive_bool => ActivationStatus::Restrictive,
        Value::Null | Value::Bool(_) => ActivationStatus::NonRestrictive,
        _ => ActivationStatus::Invalid("must be a Boolean"),
    }
}

fn resolve_guard(
    selection: &Selection<'_>,
    canonical: &str,
    alias: &str,
    restrictive_bool: bool,
    selected_bool: &impl Fn(&str) -> Option<bool>,
) -> Option<ClaudeActivationCandidate> {
    let mut direct: Vec<&AuthoredLeaf> = Vec::new();
    let mut active: Vec<&AuthoredLeaf> = Vec::new();
    let mut indeterminate: Vec<&AuthoredLeaf> = Vec::new();

    for leaf in &selection.leaves {
        if leaf.key != canonical && leaf.key != alias {
            continue;
        }
        match leaf.param.as_deref() {
            None => direct.push(leaf),
            Some(param) => match selected_bool(param) {
                Some(false) => {},
                Some(true) => active.push(leaf),
                None => indeterminate.push(leaf),
            },
        }
    }

    if direct.is_empty() && active.is_empty() && indeterminate.is_empty() {
        return None;
    }

    let mut active_cleared = false;
    if !active.is_empty() {
        if let Some(candidate) = resolve_active(&active, canonical, restrictive_bool) {
            if !matches!(candidate.status, ActivationStatus::NonRestrictive) {
                return Some(candidate);
            }
            active_cleared = true;
        }
    }

    // Check indeterminate branches (undeclared or non-Boolean selectors) for any restrictive or
    // invalid leaf that could apply.
    if let Some(candidate) = first_concerning(&indeterminate, restrictive_bool) {
        return Some(candidate);
    }

    if active_cleared {
        return active.first().map(|leaf| ClaudeActivationCandidate {
            path: leaf.path.clone(),
            status: ActivationStatus::NonRestrictive,
            read_by_claude: leaf.key == canonical && !selection.unknown_writers,
        });
    }

    // Fall back to direct leaves (including beside a malformed `when` container).
    if !direct.is_empty() {
        return resolve_block(
            &direct,
            canonical,
            restrictive_bool,
            !selection.unknown_writers,
        );
    }
    None
}

fn resolve_active(
    active: &[&AuthoredLeaf],
    canonical: &str,
    restrictive_bool: bool,
) -> Option<ClaudeActivationCandidate> {
    let params: BTreeSet<&str> = active
        .iter()
        .filter_map(|leaf| leaf.param.as_deref())
        .collect();
    if params.len() > 1 {
        return Some(ClaudeActivationCandidate {
            path: active[0].path.clone(),
            status: ActivationStatus::Invalid("multiple active `when` branches set the same guard"),
            read_by_claude: false,
        });
    }
    resolve_block(active, canonical, restrictive_bool, true)
}

fn first_concerning(
    leaves: &[&AuthoredLeaf],
    restrictive_bool: bool,
) -> Option<ClaudeActivationCandidate> {
    for leaf in leaves {
        let status = classify_bool(&leaf.value, restrictive_bool);
        if matches!(
            status,
            ActivationStatus::Restrictive | ActivationStatus::Invalid(_)
        ) {
            return Some(ClaudeActivationCandidate {
                path: leaf.path.clone(),
                status,
                read_by_claude: false,
            });
        }
    }
    None
}

fn resolve_block(
    leaves: &[&AuthoredLeaf],
    canonical: &str,
    restrictive_bool: bool,
    clean_block: bool,
) -> Option<ClaudeActivationCandidate> {
    let first = *leaves.first()?;
    for other in &leaves[1..] {
        if other.value != first.value {
            return Some(ClaudeActivationCandidate {
                path: first.path.clone(),
                status: ActivationStatus::Invalid("conflicting alias values in the same block"),
                read_by_claude: false,
            });
        }
    }
    let winner = leaves
        .iter()
        .copied()
        .find(|leaf| leaf.key == canonical)
        .unwrap_or(first);
    let status = classify_bool(&winner.value, restrictive_bool);
    let read_by_claude =
        clean_block && winner.key == canonical && !matches!(status, ActivationStatus::Invalid(_));
    Some(ClaudeActivationCandidate {
        path: winner.path.clone(),
        status,
        read_by_claude,
    })
}
