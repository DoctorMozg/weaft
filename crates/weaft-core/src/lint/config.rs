//! Decode and apply the manifest's lint-only rule levels and artifact allowances.
//!
//! Layers: `aliases` -> `block` (decoding) -> `allow` (selectors) -> this file.

mod aliases;
mod allow;
mod block;

use self::aliases::ALIASES;
use self::allow::resolve_allowances;
use self::block::{
    as_mapping, issue_diagnostic, named_entries, note_inactive, parse_level, parse_profiles,
    validate_keys,
};
use crate::diag::{Diagnostic, Severity};
use crate::ir::{INVALID_LINT_TAG, Project};
use weaft_hosts::rules::{self, Level, Scope};
use yaml_serde::Value;

/// Apply levels after strict mode and give artifact allowances the final say.
pub(super) fn apply(project: &Project, findings: &mut Vec<Diagnostic>) {
    apply_inner(project, findings, true);
}

/// Apply configured rule levels and artifact allowances to extra findings (such as CLI dry-run
/// diagnostics) without re-emitting lint-config validation findings.
pub(super) fn apply_rules_only(project: &Project, findings: &mut Vec<Diagnostic>) {
    apply_inner(project, findings, false);
}

fn apply_inner(project: &Project, findings: &mut Vec<Diagnostic>, emit_config_findings: bool) {
    let Some(raw) = &project.info.lint else {
        return;
    };
    if let Value::Tagged(invalid) = raw {
        if invalid.tag == INVALID_LINT_TAG {
            if emit_config_findings {
                let message = invalid
                    .value
                    .as_str()
                    .unwrap_or("cannot decode lint config");
                findings.push(Diagnostic::error(&rules::WLF001, message));
            }
            return;
        }
    }
    let mut config_findings = Vec::new();
    let Some(block) = as_mapping(raw, "lint", &mut config_findings) else {
        if emit_config_findings {
            findings.extend(config_findings);
        }
        return;
    };
    validate_keys(block, &mut config_findings);
    let profiles = parse_profiles(block, &mut config_findings);
    let entries = named_entries(block, "rules", &mut config_findings)
        .into_iter()
        .filter_map(|(key, value)| parse_level(key, value, &mut config_findings))
        .collect::<Vec<_>>();
    note_inactive(
        entries.iter().map(|(key, _)| key.as_str()),
        &profiles,
        &mut config_findings,
    );
    let levels = rules::resolve_levels(rules::all(), Scope::EmbeddedCompiler, ALIASES, &entries);
    config_findings.extend(levels.issues().iter().filter_map(issue_diagnostic));
    let allowances = resolve_allowances(block, project, &profiles, &mut config_findings);

    findings.retain_mut(|finding| {
        let rule = finding.rule();
        if !rule.configurable() {
            return true;
        }
        match levels.level_for(rule) {
            Some(Level::Off) => return false,
            Some(Level::Warn) => finding.severity = Severity::Warning,
            Some(Level::Error) => finding.severity = Severity::Error,
            None => {},
        }
        !finding.artifact.as_ref().is_some_and(|artifact| {
            allowances.iter().any(|allowance| {
                allowance.rules.contains(rule)
                    && allowance.matches(artifact, finding.plugin.as_deref())
            })
        })
    });
    if emit_config_findings {
        findings.extend(config_findings);
    }
}

pub(super) fn profiles(project: &Project) -> Vec<&'static str> {
    project
        .info
        .lint
        .as_ref()
        .and_then(Value::as_mapping)
        .map_or_else(Vec::new, |block| parse_profiles(block, &mut Vec::new()))
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
