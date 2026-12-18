//! Report unrecognized top-level source fields on kinds with authored field mappings. Override
//! positions are reported by the represented-field pass, which reuses [`edit_distance`].

use super::top_level_known;
use crate::diag::Diagnostic;
use crate::ir::{Project, SINGLETON_KEY, Unit};
use weaft_hosts::capability::{self, CODEX, FieldSource};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC005;

/// Check top-level authored fields against the top-level known names.
pub(super) fn check(project: &Project) -> Vec<Diagnostic> {
    super::per_unit(project, check_unit)
}

/// The pass for one unit; [`super::per_unit`] tags each finding with the unit's plugin.
fn check_unit(unit: Unit<'_>) -> Vec<Diagnostic> {
    let mut findings = Vec::new();
    for artifact in unit.artifacts() {
        let known = top_level_known(artifact.kind);
        if known.is_empty() {
            continue;
        }

        for key in artifact.frontmatter.fields.keys() {
            if key == SINGLETON_KEY || known.contains(key.as_str()) {
                continue;
            }

            let mut finding = Diagnostic::warning(&WLC005, format!("unknown field `{key}`"))
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_field(None, key)
                .with_source_identity(&artifact.source_path, &unit.project.root);
            let supplied = host_supplies_field(artifact.kind, key);
            let suggestion = known
                .iter()
                .filter_map(|&candidate| {
                    edit_distance(key, candidate).map(|distance| (distance, candidate))
                })
                .min()
                .map(|(_, candidate)| format!("Did you mean `{candidate}`?"));
            let help = match (supplied, suggestion) {
                (Some(supplied), Some(suggestion)) => Some(format!("{supplied} {suggestion}")),
                (supplied, suggestion) => supplied.or(suggestion),
            };
            if let Some(help) = help {
                finding = finding.with_help(help);
            }
            findings.push(finding);
        }
    }
    findings
}

/// Explain the generated fields whose names can look like valid source keys.
fn host_supplies_field(kind: ArtifactKind, key: &str) -> Option<String> {
    capability::all().iter().find_map(|host| {
        host.kinds.get(kind).field_map.0.iter().find_map(|rule| {
            let emitted = rule.emitted?;
            if rule.canonical.key() != key {
                return None;
            }
            match rule.canonical {
                FieldSource::Const { value, .. } => {
                    Some(format!("`{}` sets `{emitted}: {value}`.", host.id))
                },
                _ if rule.transform && host.id == CODEX.id && key == "developer_instructions" => {
                    Some(format!(
                        "`{}` fills `{emitted}` from the rendered body.",
                        host.id
                    ))
                },
                _ => None,
            }
        })
    })
}

/// Levenshtein distance for close spellings, with one row sized to the canonical key.
pub(super) fn edit_distance(key: &str, candidate: &str) -> Option<usize> {
    const MAX_DISTANCE: usize = 2;

    let width = candidate.chars().count();
    if key.chars().count().abs_diff(width) > MAX_DISTANCE {
        return None;
    }

    let mut row: Vec<_> = (0..=width).collect();
    for (i, authored) in key.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, canonical) in candidate.chars().enumerate() {
            let above = row[j + 1];
            let cost = usize::from(authored != canonical);
            row[j + 1] = (diagonal + cost).min(row[j] + 1).min(above + 1);
            diagonal = above;
        }
    }

    (row[width] <= MAX_DISTANCE).then_some(row[width])
}

#[cfg(test)]
mod tests {
    use crate::diag::{Diagnostic, Severity};
    use crate::ir::Artifact;
    use crate::lint::field_test_support::{findings, project};
    use weaft_hosts::kind::ArtifactKind::{Command, Instruction, McpServer, Skill, Subagent};
    use weaft_hosts::rules::{WLC003, WLC004, WLC005};

    fn unknown_subagent_field(fields: &str, host: &str, key: &str) -> Diagnostic {
        let actual = findings(&project(Subagent, fields, &[host]), false);
        let [finding] = actual.as_slice() else {
            panic!("expected one finding for {key}: {actual:?}");
        };
        assert_eq!(finding.rule(), &WLC005, "{finding:?}");
        assert!(finding.message.contains(key), "{finding:?}");
        finding.clone()
    }

    /// A suggestion can appear in either part of the diagnostic.
    fn diagnostic_text(finding: &Diagnostic) -> String {
        format!(
            "{} {}",
            finding.message,
            finding.help.as_deref().unwrap_or_default()
        )
        .to_ascii_lowercase()
    }

    fn suggested_subagent_fields(text: &str) -> Vec<&str> {
        text.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
            .filter(|word| {
                matches!(
                    *word,
                    "name" | "description" | "model" | "tools" | "readonly" | "is_background"
                )
            })
            .collect()
    }

    #[test]
    fn suggests_readonly_for_a_close_top_level_typo() {
        let finding = unknown_subagent_field("read_only: true", "claude-code", "read_only");
        assert_eq!(
            suggested_subagent_fields(&diagnostic_text(&finding)),
            ["readonly"],
            "{finding:?}"
        );
    }

    #[test]
    fn suggests_a_key_at_distance_two_but_not_three() {
        let near = unknown_subagent_field("read__only: true", "claude-code", "read__only");
        assert_eq!(
            suggested_subagent_fields(&diagnostic_text(&near)),
            ["readonly"],
            "{near:?}"
        );
        let far = unknown_subagent_field("read___only: true", "claude-code", "read___only");
        let text = diagnostic_text(&far);
        assert!(
            suggested_subagent_fields(&text).is_empty() && !text.contains("did you mean"),
            "{far:?}"
        );
    }

    #[test]
    fn equal_distance_suggestions_choose_the_lexically_first_key() {
        let finding = unknown_subagent_field("mool: true", "claude-code", "mool");
        assert_eq!(
            suggested_subagent_fields(&diagnostic_text(&finding)),
            ["model"],
            "{finding:?}"
        );
    }

    #[test]
    fn agents_md_skill_typo_suggests_the_key_from_other_hosts() {
        let actual = findings(
            &project(Skill, "allowed_tool: [Read]", &["agents-md"]),
            false,
        );
        let [finding] = actual.as_slice() else {
            panic!("expected one finding for allowed_tool: {actual:?}");
        };
        assert_eq!(finding.rule(), &WLC005, "{finding:?}");
        assert!(
            finding
                .message
                .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                .any(|word| word == "allowed_tool"),
            "{finding:?}"
        );
        assert!(
            diagnostic_text(finding).contains("allowed_tools"),
            "{finding:?}"
        );
    }

    #[test]
    fn rejects_claude_output_keys_authored_as_top_level_fields() {
        for (fields, key) in [
            ("disallowedTools: [Write]", "disallowedTools"),
            ("background: true", "background"),
        ] {
            unknown_subagent_field(fields, "claude-code", key);
        }
    }

    #[test]
    fn warns_about_authored_values_supplied_by_a_host() {
        let mode = unknown_subagent_field("mode: primary", "opencode", "mode");
        let mode_text = diagnostic_text(&mode).replace(['`', '"', '\''], "");
        assert!(
            mode_text.contains("opencode")
                && ["mode: subagent", "mode to subagent", "mode is subagent"]
                    .iter()
                    .any(|phrase| mode_text.contains(phrase)),
            "{mode:?}"
        );

        let instructions = unknown_subagent_field(
            "developer_instructions: Authored value",
            "codex",
            "developer_instructions",
        );
        let instructions_text = diagnostic_text(&instructions);
        assert!(
            instructions_text.contains("codex")
                && [
                    "from the rendered body",
                    "uses the rendered body",
                    "rendered body supplies",
                ]
                .iter()
                .any(|phrase| instructions_text.contains(phrase)),
            "{instructions:?}"
        );
    }

    #[test]
    fn unknown_target_override_keys_report_their_full_path() {
        let fields = "targets:\n  cursor:\n    read_only: true";
        let actual = findings(&project(Subagent, fields, &["cursor"]), false);
        let [finding] = actual.as_slice() else {
            panic!("expected one finding for targets.cursor.read_only: {actual:?}");
        };
        assert_eq!(finding.rule(), &WLC005, "{finding:?}");
        assert!(
            finding.message.contains("targets.cursor.read_only"),
            "{finding:?}"
        );
        assert_eq!(finding.host.as_deref(), Some("cursor"), "{finding:?}");
    }

    #[test]
    fn does_not_lint_extra_fields_on_commands_or_merged_instructions() {
        for (kind, host) in [(Command, "claude-code"), (Instruction, "agents-md")] {
            let actual = findings(&project(kind, "extra: true", &[host]), false);
            assert!(actual.is_empty(), "{kind:?}: {actual:?}");
        }
    }

    #[test]
    fn does_not_lint_an_mcp_singletons_opaque_fields() {
        let mut project = project(Subagent, "", &["claude-code"]);
        let payload = yaml_serde::from_str("mcpServers: {example: {command: local-mcp}}")
            .expect("valid singleton fixture");
        project.artifacts = vec![Artifact::from_singleton(McpServer, "mcp", payload)];
        let actual = findings(&project, false);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn inert_values_still_expose_unknown_keys() {
        for value in ["false", "null", "''", "[]"] {
            let fields = format!("model: {value}\nread_only: {value}\nbackground: {value}");
            let actual = findings(&project(Subagent, &fields, &["codex"]), false);
            assert_eq!(actual.len(), 2, "{value}: {actual:?}");
            for key in ["read_only", "background"] {
                assert!(
                    actual.iter().any(|finding| {
                        finding.rule() == &WLC005 && finding.message.contains(key)
                    }),
                    "{key} with {value}: {actual:?}"
                );
            }
        }
    }

    #[test]
    fn strict_keeps_all_field_findings_at_warning_level() {
        let fields = "readonly: true\ntools: [Read, Bash]\nread_only: true";
        let actual = findings(&project(Subagent, fields, &["claude-code", "cursor"]), true);
        assert_eq!(actual.len(), 3, "{actual:?}");
        for rule in [&WLC003, &WLC004, &WLC005] {
            assert!(
                actual.iter().any(|finding| {
                    finding.rule() == rule && finding.severity == Severity::Warning
                }),
                "expected {rule} at warning level: {actual:?}",
            );
        }
    }
}
