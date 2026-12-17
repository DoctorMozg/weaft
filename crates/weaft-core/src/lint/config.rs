//! Decode and apply the manifest's lint-only rule levels and artifact allowances.

use crate::diag::{ArtifactRef, Diagnostic, Severity};
use crate::ir::{Artifact, Project};
use crate::parse::INVALID_LINT_TAG;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{self, Alias, ConfigIssue, Level, Scope, SetResolution};
use yaml_serde::{Mapping, Value};

const EMPTY_RENDER_ALIAS: &str = "empty_render";

/// Compiler aliases, including legacy names accepted until 1.0.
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
        name: EMPTY_RENDER_ALIAS,
        codes: &["WLT003"],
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
    artifacts: Vec<Selected<'a>>,
}

/// An artifact picked by a selector, with the plugin it belongs to (`None` outside plugins).
type Selected<'a> = (Option<&'a str>, &'a Artifact);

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

fn validate_keys(block: &Mapping, diagnostics: &mut Vec<Diagnostic>) {
    for key in block.keys() {
        if !matches!(key.as_str(), Some("rules" | "allow" | "profiles")) {
            diagnostics.push(Diagnostic::error(
                &rules::WLF001,
                format!("unknown lint config key {key:?}; expected `rules`, `allow` or `profiles`"),
            ));
        }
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

fn parse_profiles(block: &Mapping, diagnostics: &mut Vec<Diagnostic>) -> Vec<&'static str> {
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

fn note_inactive<'a>(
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

impl Allowance<'_> {
    /// Match the compiler's canonical identity, including the authored name of a plugin, within
    /// the plugin that raised the finding.
    fn matches(&self, reference: &ArtifactRef, plugin: Option<&str>) -> bool {
        self.artifacts.iter().any(|(owner, artifact)| {
            *owner == plugin
                && artifact.kind == reference.kind
                && artifact.frontmatter.name == reference.name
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
fn issue_diagnostic(issue: &ConfigIssue) -> Option<Diagnostic> {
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

/// Validate exact selector collisions across the map and keep a rule set per artifact list.
fn resolve_allowances<'a>(
    block: &Mapping,
    project: &'a Project,
    profiles: &[&str],
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Allowance<'a>> {
    let entries = named_entries(block, "allow", diagnostics);
    note_inactive(entries.iter().map(|(key, _)| *key), profiles, diagnostics);
    // Level resolution detects ID/alias collisions; set resolution combines overlapping selectors.
    let keys: Vec<_> = entries
        .iter()
        .map(|(key, _)| ((*key).to_owned(), Level::Off))
        .collect();
    let validation = rules::resolve_levels(rules::all(), Scope::EmbeddedCompiler, ALIASES, &keys);
    diagnostics.extend(validation.issues().iter().filter_map(issue_diagnostic));

    keys.into_iter()
        .zip(entries)
        .map(|((key, _), (_, value))| Allowance {
            rules: rules::resolve_set(
                rules::all(),
                Scope::EmbeddedCompiler,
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
) -> Vec<Selected<'a>> {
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
///
/// In a collection a selector spans every unit. One that matches the same artifact in two plugins
/// is ambiguous: there is no plugin-qualified selector yet (follow-up to alignment.md A3).
fn select_artifact<'a>(
    project: &'a Project,
    selector: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Selected<'a>> {
    let qualified = selector.split_once(':');
    let mut selected = project
        .units()
        .into_iter()
        .flat_map(|unit| {
            unit.artifacts()
                .iter()
                .map(move |a| (unit.plugin_name(), a))
        })
        .filter(|(_, artifact)| match qualified {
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
    let mut candidates: Vec<_> = std::iter::once(first)
        .chain(selected)
        .map(|(plugin, artifact)| {
            let (kind, name) = qualified_parts(artifact);
            plugin.map_or_else(
                || format!("{kind}:{name}"),
                |plugin| format!("{plugin}/{kind}:{name}"),
            )
        })
        .collect();
    // A bare name must match one declaration; a qualified selector may match repeated
    // declarations of one artifact (reported by WLX001) but not the same artifact in two plugins.
    let declarations = candidates.len();
    candidates.sort_unstable();
    candidates.dedup();
    let ambiguous = if qualified.is_none() {
        declarations > 1
    } else {
        candidates.len() > 1
    };
    if ambiguous {
        diagnostics.push(Diagnostic::error(
            &rules::WLF001,
            format!(
                "ambiguous lint.allow artifact selector `{selector}` matches multiple declarations ({})",
                candidates.join(", ")
            ),
        ));
        return None;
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
            info: yaml_serde::from_str(&format!("name: fixture\nversion: '0.1'\nlint: {config}"))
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
            yaml_serde::from_str("{allow: {token_budget: [example]}}").expect("valid lint YAML");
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

    #[test]
    fn allow_selector_shared_by_two_plugins_is_ambiguous_and_suppresses_nothing() {
        use crate::plugin::test_support::{collection_project, prose};
        let skill = || prose(ArtifactKind::Skill, "dup", "", "Body.");
        let mut project = collection_project(
            std::path::Path::new("/tmp/allow-two"),
            &[("alpha", vec![skill()]), ("beta", vec![skill()])],
        );
        project.info.lint = Some(yaml_serde::from_str("{allow: {WLC001: [skill:dup]}}").unwrap());
        let drop = |plugin| {
            Diagnostic::warning(&rules::WLC001, "drop")
                .with_artifact(ArtifactKind::Skill, "dup")
                .with_plugin(Some(plugin))
        };
        let mut findings = vec![drop("alpha"), drop("beta")];

        apply(&project, &mut findings);

        assert_eq!(
            findings
                .iter()
                .filter(|d| d.rule() == &rules::WLC001)
                .count(),
            2
        );
        let ambiguous: Vec<_> = findings
            .iter()
            .filter(|d| d.rule() == &rules::WLF001)
            .collect();
        assert_eq!(ambiguous.len(), 1, "{findings:?}");
        assert!(
            ambiguous[0]
                .message
                .contains("(alpha/skill:dup, beta/skill:dup)")
        );
    }

    #[test]
    fn allow_selector_matches_only_the_owning_plugin() {
        use crate::plugin::test_support::{collection_project, prose};
        let mut project = collection_project(
            std::path::Path::new("/tmp/allow-one"),
            &[(
                "alpha",
                vec![prose(ArtifactKind::Skill, "only", "", "Body.")],
            )],
        );
        project.info.lint = Some(yaml_serde::from_str("{allow: {WLC001: [only]}}").unwrap());
        let drop = |plugin: Option<&str>| {
            Diagnostic::warning(&rules::WLC001, "drop")
                .with_artifact(ArtifactKind::Skill, "only")
                .with_plugin(plugin)
        };
        let mut findings = vec![drop(Some("alpha")), drop(None)];

        apply(&project, &mut findings);

        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].plugin.is_none());
    }
}
