//! Decode the `lint:` manifest block: shape checks, profiles, rule levels and registry issues.

use super::aliases::EMPTY_RENDER_ALIAS;
use crate::diag::Diagnostic;
use weaft_hosts::rules::{self, ConfigIssue, Level};
use yaml_serde::{Mapping, Value};

pub(super) fn validate_keys(block: &Mapping, diagnostics: &mut Vec<Diagnostic>) {
    for key in block.keys() {
        if !matches!(key.as_str(), Some("rules" | "allow" | "profiles")) {
            diagnostics.push(Diagnostic::error(
                &rules::WLF001,
                format!("unknown lint config key {key:?}; expected `rules`, `allow` or `profiles`"),
            ));
        }
    }
}

pub(super) fn parse_profiles(
    block: &Mapping,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<&'static str> {
    let Some(value) = block.get("profiles") else {
        return Vec::new();
    };
    let Some(items) = value.as_sequence() else {
        diagnostics.push(Diagnostic::error(
            &rules::WLF001,
            "lint.profiles expects a list",
        ));
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let profile = rules::PROFILES
                .iter()
                .copied()
                .find(|profile| item.as_str() == Some(profile));
            if profile.is_none() {
                diagnostics.push(Diagnostic::error(
                    &rules::WLF001,
                    format!("unknown lint.profiles entry {item:?}"),
                ));
            }
            profile
        })
        .collect()
}

pub(super) fn note_inactive<'a>(
    selectors: impl Iterator<Item = &'a str>,
    profiles: &[&str],
    diagnostics: &mut Vec<Diagnostic>,
) {
    for key in selectors {
        if let Some(profile) = rules::inactive_profile(key, profiles) {
            diagnostics.push(Diagnostic::warning(
                &rules::WLF004,
                format!("Lint selector `{key}` requires the `{profile}` profile"),
            ));
        }
    }
}

/// Collect map entries and diagnose shape errors without blocking the other lint passes.
pub(super) fn named_entries<'a>(
    block: &'a Mapping,
    section: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<(&'a str, &'a Value)> {
    let path = format!("lint.{section}");
    let Some(mapping) = block
        .get(section)
        .and_then(|value| as_mapping(value, &path, diagnostics))
    else {
        return Vec::new();
    };
    mapping
        .iter()
        .filter_map(|(key, value)| {
            if let Some(key) = key.as_str() {
                return Some((key, value));
            }
            diagnostics.push(Diagnostic::error(
                &rules::WLF001,
                format!("{path} expects string keys, got {key:?}"),
            ));
            None
        })
        .collect()
}

/// Reject scalars, sequences and null anywhere a config mapping is required.
pub(super) fn as_mapping<'a>(
    value: &'a Value,
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<&'a Mapping> {
    if let Some(mapping) = value.as_mapping() {
        return Some(mapping);
    }
    diagnostics.push(Diagnostic::error(
        &rules::WLF001,
        format!("{path} expects a map, got {value:?}"),
    ));
    None
}

/// Read the level from a string so YAML booleans and numbers cannot become selectors or levels.
pub(super) fn parse_level(
    key: &str,
    value: &Value,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<(String, Level)> {
    if let Some(level) = value.as_str().and_then(Level::parse) {
        return Some((key.to_owned(), level));
    }
    diagnostics.push(Diagnostic::error(
        &rules::WLF001,
        format!("lint.rules.{key} expects `off`, `warn` or `error`, got {value:?}"),
    ));
    None
}

/// Convert registry issues here so the registry remains independent of weaft diagnostics.
pub(super) fn issue_diagnostic(issue: &ConfigIssue) -> Option<Diagnostic> {
    let diagnostic = match issue {
        ConfigIssue::Alias { key, .. } if key == EMPTY_RENDER_ALIAS => return None,
        // Route notices accept configuration without effect (ADR-0028 D5, owner ruling 2).
        ConfigIssue::NotConfigurable { code, .. } if *code == rules::WLH005.code() => return None,
        ConfigIssue::NotConfigurable { .. } | ConfigIssue::Conflict { .. } => {
            Diagnostic::error(&rules::WLF001, issue.message())
        },
        _ => Diagnostic::warning(&rules::WLF004, issue.message()),
    };
    Some(diagnostic)
}
