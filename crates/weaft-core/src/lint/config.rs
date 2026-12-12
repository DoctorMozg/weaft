//! Decode and apply the manifest's lint-only rule levels and artifact allowances.

use crate::diag::{ArtifactRef, Diagnostic, Severity};
use crate::ir::{Artifact, Project};
use crate::parse::INVALID_LINT_TAG;
use serde_yaml_ng::{Mapping, Value};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{self, Alias, ConfigIssue, Level, Owner, SetResolution};

/// Legacy names accepted by weaft until 1.0, including names of protected rules.
const ALIASES: &[Alias] = &[
    Alias {
        name: "dropped",
        codes: &["WLC001"],
    },
    Alias {
        name: "empty_intersection",
        codes: &["WLC002"],
    },
    Alias {
        name: "ask_user_in_subagent",
        codes: &["WLC007"],
    },
    Alias {
        name: "ask_user_unsupported",
        codes: &["WLC006"],
    },
    Alias {
        name: "token_budget",
        codes: &["WLB001", "WLB002"],
    },
    Alias {
        name: "unused_parameter",
        codes: &["WLT002"],
    },
    Alias {
        name: "field_not_represented",
        codes: &["WLC003"],
    },
    Alias {
        name: "field_partly_represented",
        codes: &["WLC004"],
    },
    Alias {
        name: "field_unknown",
        codes: &["WLC005"],
    },
    Alias {
        name: "render",
        codes: &["WLT001"],
    },
    Alias {
        name: "required",
        codes: &["WLS001"],
    },
    Alias {
        name: "duplicate_name",
        codes: &["WLX001"],
    },
    Alias {
        name: "invalid_name",
        codes: &["WLS002"],
    },
    Alias {
        name: "duplicate_skill",
        codes: &["WLX002"],
    },
    Alias {
        name: "missing_skill_md",
        codes: &["WLS003"],
    },
    Alias {
        name: "invalid_target_id",
        codes: &["WLF002"],
    },
    Alias {
        name: "config",
        codes: &["WLF001"],
    },
];

/// The rule set and artifact identities covered by one allow entry.
struct Allowance<'a> {
    rules: SetResolution,
    artifacts: Vec<&'a Artifact>,
}

/// Apply levels after strict mode and give artifact allowances the final say.
pub(super) fn apply(project: &Project, findings: &mut Vec<Diagnostic>) {
    let Some(raw) = &project.info.lint else {
        return;
    };
    if let Value::Tagged(invalid) = raw {
        if invalid.tag == INVALID_LINT_TAG {
            let message = invalid
                .value
                .as_str()
                .unwrap_or("cannot decode lint config");
            findings.push(Diagnostic::error(&rules::WLF001, message));
            return;
        }
    }
    let Some(block) = as_mapping(raw, "lint", findings) else {
        return;
    };
    let mut config_findings = Vec::new();
    for key in block.keys() {
        if !matches!(key.as_str(), Some("rules" | "allow")) {
            config_findings.push(Diagnostic::error(
                &rules::WLF001,
                format!("unknown lint config key {key:?}; expected `rules` or `allow`"),
            ));
        }
    }

    let entries = named_entries(block, "rules", &mut config_findings)
        .into_iter()
        .filter_map(|(key, value)| parse_level(key, value, &mut config_findings))
        .collect::<Vec<_>>();
    let levels = rules::resolve_levels(rules::all(), Owner::Weaft, ALIASES, &entries);
    config_findings.extend(levels.issues().iter().map(issue_diagnostic));
    let allowances = resolve_allowances(block, project, &mut config_findings);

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
            allowances
                .iter()
                .any(|allowance| allowance.rules.contains(rule) && allowance.matches(artifact))
        })
    });
    findings.extend(config_findings);
}

impl Allowance<'_> {
    /// Match the compiler's canonical identity, including the authored name of a plugin.
    fn matches(&self, reference: &ArtifactRef) -> bool {
        self.artifacts.iter().any(|artifact| {
            artifact.kind == reference.kind && artifact.frontmatter.name == reference.name
        })
    }
}

/// Collect map entries and diagnose shape errors without blocking the other lint passes.
fn named_entries<'a>(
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
fn as_mapping<'a>(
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
fn parse_level(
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
fn issue_diagnostic(issue: &ConfigIssue) -> Diagnostic {
    match issue {
        ConfigIssue::NotConfigurable { .. } | ConfigIssue::Conflict { .. } => {
            Diagnostic::error(&rules::WLF001, issue.message())
        },
        _ => Diagnostic::warning(&rules::WLF004, issue.message()),
    }
}

/// Validate exact selector collisions across the map and keep a rule set per artifact list.
fn resolve_allowances<'a>(
    block: &Mapping,
    project: &'a Project,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Allowance<'a>> {
    let entries = named_entries(block, "allow", diagnostics);
    // Level resolution detects ID/alias collisions; set resolution combines overlapping selectors.
    let keys: Vec<_> = entries
        .iter()
        .map(|(key, _)| ((*key).to_owned(), Level::Off))
        .collect();
    let validation = rules::resolve_levels(rules::all(), Owner::Weaft, ALIASES, &keys);
    diagnostics.extend(validation.issues().iter().map(issue_diagnostic));

    keys.into_iter()
        .zip(entries)
        .map(|((key, _), (_, value))| Allowance {
            rules: rules::resolve_set(
                rules::all(),
                Owner::Weaft,
                ALIASES,
                std::slice::from_ref(&key),
            ),
            artifacts: allow_artifacts(project, &key, value, diagnostics),
        })
        .collect()
}

/// Decode one allow list with independent diagnostics for each malformed selector.
fn allow_artifacts<'a>(
    project: &'a Project,
    key: &str,
    value: &Value,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<&'a Artifact> {
    let Some(items) = value.as_sequence() else {
        diagnostics.push(Diagnostic::error(
            &rules::WLF001,
            format!("lint.allow.{key} expects a list of artifact selectors, got {value:?}"),
        ));
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            if let Some(selector) = item.as_str() {
                return select_artifact(project, selector, diagnostics);
            }
            diagnostics.push(Diagnostic::error(
                &rules::WLF001,
                format!("lint.allow.{key} expects string artifact selectors, got {item:?}"),
            ));
            None
        })
        .collect()
}

/// Resolve bare names and qualified selectors against artifacts that are actually declared.
fn select_artifact<'a>(
    project: &'a Project,
    selector: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<&'a Artifact> {
    let qualified = selector.split_once(':');
    let units = project.units();
    let mut selected = units
        .iter()
        .flat_map(|unit| unit.artifacts())
        .filter(|artifact| match qualified {
            Some(parts) => qualified_parts(artifact) == parts,
            None => artifact.frontmatter.name == selector,
        });
    let Some(first) = selected.next() else {
        diagnostics.push(Diagnostic::warning(
            &rules::WLF004,
            format!("unknown lint.allow artifact selector `{selector}`"),
        ));
        return None;
    };
    if qualified.is_none() {
        let mut candidates: Vec<_> = std::iter::once(first)
            .chain(selected)
            .map(|artifact| {
                let (kind, name) = qualified_parts(artifact);
                format!("{kind}:{name}")
            })
            .collect();
        if candidates.len() > 1 {
            candidates.sort_unstable();
            candidates.dedup();
            diagnostics.push(Diagnostic::error(
                &rules::WLF001,
                format!(
                    "ambiguous lint.allow artifact selector `{selector}` matches multiple declarations ({})",
                    candidates.join(", ")
                ),
            ));
            return None;
        }
    }
    Some(first)
}

/// Singleton selectors use stable manifest keys, even when a plugin has an authored name.
fn qualified_parts(artifact: &Artifact) -> (&'static str, &str) {
    match artifact.kind {
        ArtifactKind::Settings => ("manifest", "settings"),
        ArtifactKind::McpServer => ("manifest", "mcp"),
        ArtifactKind::Plugin => ("manifest", "plugin"),
        ArtifactKind::Ignore => ("manifest", "ignore"),
        kind => (kind.serde_name(), &artifact.frontmatter.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Build the IR directly to exercise the artifact identities carried by diagnostics.
    fn project(config: &str, artifacts: Vec<Artifact>) -> Project {
        Project {
            info: serde_yaml_ng::from_str(&format!(
                "name: fixture\nversion: '0.1'\nlint: {config}"
            ))
            .expect("valid manifest YAML"),
            artifacts,
            root: PathBuf::new(),
            collection: None,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn manifest_plugin_selector_matches_the_authored_diagnostic_name() {
        let plugin = Artifact::from_singleton(ArtifactKind::Plugin, "my-plugin", Value::Null);
        let project = project("{allow: {WLC001: [manifest:plugin]}}", vec![plugin]);
        let mut findings = vec![
            Diagnostic::warning(&rules::WLC001, "plugin drop")
                .with_artifact(ArtifactKind::Plugin, "my-plugin"),
            Diagnostic::warning(&rules::WLC001, "skill drop")
                .with_artifact(ArtifactKind::Skill, "my-plugin"),
        ];

        apply(&project, &mut findings);

        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].message, "skill drop");
    }

    #[test]
    fn unique_bare_name_and_budget_alias_match_both_bands() {
        let mut project = super::super::field_test_support::project(ArtifactKind::Skill, "", &[]);
        project.info.lint =
            serde_yaml_ng::from_str("{allow: {token_budget: [example]}}").expect("valid lint YAML");
        let mut findings = [&rules::WLB001, &rules::WLB002]
            .into_iter()
            .map(|rule| {
                Diagnostic::warning(rule, "budget").with_artifact(ArtifactKind::Skill, "example")
            })
            .collect();

        apply(&project, &mut findings);

        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule(), &rules::WLF004);
        assert!(findings[0].message.contains("WLB001"));
        assert!(findings[0].message.contains("WLB002"));
    }

    #[test]
    fn malformed_allow_list_does_not_prevent_reporting_other_entries() {
        let project = project(
            "{allow: {WLC001: missing, WLC003: [true], WLC004: [skill:unknown]}}",
            vec![],
        );
        let mut findings = Vec::new();

        apply(&project, &mut findings);

        let codes: Vec<_> = findings
            .iter()
            .map(|finding| finding.rule().code())
            .collect();
        assert_eq!(codes, ["WLF001", "WLF001", "WLF004"]);
    }
}
