//! Check whether each target preserves the project's authored frontmatter.

use super::{FieldPosition, artifact_hosts, authored_position, is_set, known_fields};
use crate::diag::Diagnostic;
use crate::ir::{Artifact, Project, Unit};
use crate::pipeline::resolve::{Placement, Scope, resolve};
use crate::profiles;
use std::collections::BTreeSet;
use weaft_hosts::capability::{
    CLAUDE_CODE, CLAUDE_NON_WRITING_TOOLS, CLAUDE_WRITE_TOOLS, FieldSource, HostCapabilities,
    KindCapabilities,
};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLC003, WLC004};
use weaft_hosts::serfmt::SerFormat;
use yaml_serde::Value;

/// Check the fields read by each effective host and the limits of Claude Code's denylist.
pub(super) fn check(project: &Project) -> Vec<Diagnostic> {
    super::per_unit(project, check_unit)
}

/// The pass for one unit; [`super::per_unit`] tags each finding with the unit's plugin.
fn check_unit(unit: Unit<'_>) -> Vec<Diagnostic> {
    let mut findings = Vec::new();
    let scope = Scope::for_unit(unit);
    for artifact in unit.artifacts() {
        let known = known_fields(artifact.kind);
        if known.is_empty() {
            continue;
        }
        for host in artifact_hosts(unit, &artifact.frontmatter.targets) {
            let resolved = resolve(artifact, host, scope);
            if !matches!(
                resolved.placement,
                Placement::Project | Placement::Package | Placement::Inline
            ) || resolved.layout.merge
                || resolved.cell.format == SerFormat::Json
            {
                continue;
            }
            check_host_fields(artifact, host, resolved.cell, &known, &mut findings);
            if host.id == CLAUDE_CODE.id && artifact.kind == ArtifactKind::Subagent {
                check_claude_readonly(artifact, &mut findings);
            }
        }
    }
    findings
}

/// Check top-level fields and the overrides for this host, preserving their distinct positions.
fn check_host_fields(
    artifact: &Artifact,
    host: &HostCapabilities,
    cell: &KindCapabilities,
    known: &BTreeSet<&str>,
    findings: &mut Vec<Diagnostic>,
) {
    let top_level = artifact
        .frontmatter
        .fields
        .iter()
        .map(|(key, value)| (FieldPosition::TopLevel, key.as_str(), value));
    let overrides = artifact
        .frontmatter
        .targets
        .override_for(host.id)
        .and_then(Value::as_mapping)
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((FieldPosition::Override, key.as_str()?, value)));

    for (position, key, value) in top_level.chain(overrides) {
        if !known.contains(key)
            || !is_set(value)
            || emits_at(cell, position, key)
            || (artifact.kind == ArtifactKind::Subagent
                && position == FieldPosition::TopLevel
                && profiles::PROFILE_FIELDS.contains(&key))
            || (key == "model" && profiles::opted_in(artifact))
            || (host.id == "pi"
                && host.agent_supports_tools
                && artifact.kind == ArtifactKind::Subagent
                && position == FieldPosition::TopLevel
                && key == "readonly")
            || cell.omitted_on_purpose.iter().any(|field| field.key == key)
        {
            continue;
        }
        let path = match position {
            FieldPosition::TopLevel => key.to_owned(),
            FieldPosition::Override => format!("targets.{}.{key}", host.id),
        };
        let mut finding = Diagnostic::warning(
            &WLC003,
            format!(
                "weaft does not emit the authored `{path}` field for `{}`",
                host.id
            ),
        )
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_field(Some(host.id), key);

        if artifact.kind == ArtifactKind::Subagent && matches!(key, "readonly" | "tools") {
            finding = finding.with_help(restriction_help(artifact, cell, key));
        }
        findings.push(finding);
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
fn check_claude_readonly(artifact: &Artifact, findings: &mut Vec<Diagnostic>) {
    let fields = &artifact.frontmatter.fields;
    if fields.get("readonly").and_then(Value::as_bool) != Some(true) {
        return;
    }

    let finding = |detail| {
        Diagnostic::warning(&WLC004, detail)
            .with_artifact(artifact.kind, &artifact.frontmatter.name)
            .with_field(Some(CLAUDE_CODE.id), "readonly")
    };
    let Some(tools) = fields.get("tools").filter(|value| !value.is_null()) else {
        findings.push(finding(
            "`claude-code` applies `readonly` to known write tools only. Without an explicit `tools` list, other default tools may still write.".to_owned(),
        ));
        return;
    };
    let Some(tools) = tools.as_sequence() else {
        return;
    };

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
        findings.push(finding(format!(
            "`claude-code` removes {} because `readonly` is true.{launch}",
            removed.join(", "),
        )));
    }

    let unclassified: Vec<_> = remaining
        .into_iter()
        .filter(|tool| !CLAUDE_NON_WRITING_TOOLS.items.contains(tool))
        .collect();
    if !unclassified.is_empty() {
        findings.push(finding(format!(
            "`claude-code` leaves these tools available with `readonly`: {}. These tools may still write.",
            unclassified.join(", "),
        )));
    }
}

#[cfg(test)]
mod tests {
    use crate::diag::Diagnostic;
    use crate::lint::field_test_support::{findings, project};
    use weaft_hosts::kind::ArtifactKind::{Skill, Subagent};
    use weaft_hosts::rules::{Rule, WLC003, WLC004};

    const AGENT_HOSTS: &[&str] = &["claude-code", "cursor", "opencode", "codex"];

    fn subagent_findings(fields: &str, hosts: &[&str]) -> Vec<Diagnostic> {
        findings(&project(Subagent, fields, hosts), false)
    }

    fn assert_finding(finding: &Diagnostic, rule: &Rule, terms: &[&str]) {
        assert_eq!(finding.rule(), rule, "{finding:?}");
        for term in terms {
            assert!(
                finding.message.contains(term),
                "missing {term:?}: {finding:?}"
            );
        }
    }

    #[test]
    fn warns_where_subagent_tools_are_unrepresented() {
        for fields in ["tools: [Read]", "tools: [Read]\nreadonly: false"] {
            let actual = subagent_findings(fields, AGENT_HOSTS);
            assert_eq!(actual.len(), 3, "{fields}: {actual:?}");
            for host in ["cursor", "opencode", "codex"] {
                assert!(
                    actual.iter().any(|finding| {
                        finding.rule() == &WLC003
                            && finding.message.contains("tools")
                            && finding.message.contains(host)
                    }),
                    "missing tools warning for {host}: {actual:?}"
                );
            }
        }
    }

    #[test]
    fn recognizes_model_from_hosts_outside_the_project() {
        let actual = subagent_findings("model: inherit", &["codex"]);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["model", "codex"]);
    }

    #[test]
    fn distinguishes_absent_tools_from_unrepresented_readonly() {
        let actual = subagent_findings("readonly: true", AGENT_HOSTS);
        assert_eq!(actual.len(), 3, "{actual:?}");
        for host in ["opencode", "codex"] {
            assert!(
                actual.iter().any(|finding| {
                    finding.rule() == &WLC003
                        && finding.message.contains("readonly")
                        && finding.message.contains(host)
                }),
                "missing readonly warning for {host}: {actual:?}"
            );
        }
        assert!(
            actual.iter().any(|finding| {
                finding.rule() == &WLC004
                    && finding.message.contains("readonly")
                    && finding.message.contains("claude-code")
                    && finding.message.contains("default")
                    && finding.message.contains("tools")
            }),
            "missing warning about Claude's default tools: {actual:?}"
        );
    }

    #[test]
    fn warns_about_default_tools_when_project_only_targets_claude_code() {
        for fields in [
            "readonly: true",
            "readonly: true\ntools: null",
            "readonly: true\ntools: # no active entries",
        ] {
            let actual = subagent_findings(fields, &["claude-code"]);
            assert_eq!(actual.len(), 1, "{fields}: {actual:?}");
            assert_finding(&actual[0], &WLC004, &["claude-code", "default", "tools"]);
        }
    }

    #[test]
    fn null_top_level_tools_help_names_default_tools() {
        let actual = subagent_findings(
            "tools: null\ntargets:\n  claude-code:\n    tools: [Read]",
            &["claude-code"],
        );
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["tools", "claude-code"]);
        let help = actual[0].help.as_deref().expect("Claude tools help");
        assert!(help.contains("default tools"), "{help}");
        assert!(help.contains("allowlist is not enforced"), "{help}");
    }

    #[test]
    fn uses_effective_artifact_targets_for_readonly() {
        let actual = subagent_findings(
            "readonly: true\ntargets:\n  supported: [cursor]",
            &["claude-code", "cursor", "opencode"],
        );
        assert!(actual.is_empty(), "{actual:?}");
    }

    fn cursor_keeps_readonly(help: &str) -> bool {
        let help = help.to_ascii_lowercase();
        help.contains("default tools")
            && [
                "keeps read-only",
                "read-only mode stays active",
                "read-only mode remains active",
            ]
            .iter()
            .any(|phrase| help.contains(phrase))
            && ![
                "drops read-only",
                "loses read-only",
                "read-only mode is disabled",
                "read-only mode is inactive",
                "read-only mode is not active",
                "read-only restriction is not enforced",
                "uses the authored tool allowlist",
            ]
            .iter()
            .any(|phrase| help.contains(phrase))
    }

    fn codex_drops_restriction(help: &str, restriction: &str) -> bool {
        let help = help.to_ascii_lowercase();
        let clauses: Vec<_> = help
            .split(['.', ';', '\n'])
            .filter(|clause| clause.contains(restriction))
            .collect();
        clauses.iter().any(|clause| {
            [
                "not enforced",
                "does not enforce",
                "is dropped",
                "drops ",
                "is lost",
            ]
            .iter()
            .any(|phrase| clause.contains(phrase))
        }) && !clauses.iter().any(|clause| {
            [
                "is enforced",
                "is active",
                "still enforced",
                "remains active",
                "keeps ",
                "retains ",
            ]
            .iter()
            .any(|phrase| clause.contains(phrase))
        })
    }

    #[test]
    fn help_checks_allow_rephrasing_and_reject_appended_contradictions() {
        let cursor = "Cursor uses its default tools. Read-only mode remains active.";
        assert!(cursor_keeps_readonly(cursor));
        for contradiction in [
            "Read-only mode is disabled.",
            "Read-only mode is inactive.",
            "Cursor uses the authored tool allowlist.",
        ] {
            assert!(!cursor_keeps_readonly(&format!("{cursor} {contradiction}")));
        }

        let codex = "Codex drops the read-only restriction. The authored tool allowlist is lost.";
        for restriction in ["read-only restriction", "authored tool allowlist"] {
            assert!(codex_drops_restriction(codex, restriction));
            for status in ["enforced", "active"] {
                assert!(!codex_drops_restriction(
                    &format!("{codex} The {restriction} is {status}."),
                    restriction,
                ));
            }
        }
    }

    #[test]
    fn help_describes_the_restrictions_each_host_keeps() {
        let actual = subagent_findings("tools: [Read]\nreadonly: true", &["cursor", "codex"]);
        assert_eq!(actual.len(), 3, "{actual:?}");
        let cursor_tools = actual
            .iter()
            .find(|finding| {
                finding.rule() == &WLC003
                    && finding.message.contains("tools")
                    && finding.message.contains("cursor")
            })
            .expect("cursor tools diagnostic");
        let cursor_help = cursor_tools.help.as_deref().expect("cursor tools help");
        assert!(cursor_keeps_readonly(cursor_help), "{cursor_help}");

        let codex_readonly = actual
            .iter()
            .find(|finding| {
                finding.rule() == &WLC003
                    && finding.message.contains("readonly")
                    && finding.message.contains("codex")
            })
            .expect("codex readonly diagnostic");
        let codex_tools = actual
            .iter()
            .find(|finding| {
                !std::ptr::eq(*finding, codex_readonly)
                    && finding.rule() == &WLC003
                    && finding.message.contains("tools")
                    && finding.message.contains("codex")
            })
            .expect("codex tools diagnostic");
        let tools_help = codex_tools.help.as_deref().expect("codex tools help");
        assert!(
            codex_drops_restriction(tools_help, "authored tool allowlist"),
            "{tools_help}"
        );

        let codex_help = codex_readonly.help.as_deref().expect("codex readonly help");
        for restriction in ["read-only", "authored tool allowlist"] {
            assert!(
                codex_drops_restriction(codex_help, restriction),
                "{codex_help}"
            );
        }
    }

    #[test]
    fn codex_tools_help_explains_the_lost_allowlist_with_tools_only() {
        let actual = subagent_findings("tools: [Read]", &["codex"]);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["tools", "codex"]);
        let help = actual[0].help.as_deref().expect("codex tools help");
        assert!(
            codex_drops_restriction(help, "authored tool allowlist"),
            "{help}"
        );
    }

    #[test]
    fn cursor_tools_help_without_readonly_names_only_the_default_tools() {
        for fields in ["tools: [Read]", "tools: [Read]\nreadonly: false"] {
            let actual = subagent_findings(fields, &["cursor"]);
            assert_eq!(actual.len(), 1, "{actual:?}");
            assert_finding(&actual[0], &WLC003, &["tools", "cursor"]);
            let help = actual[0].help.as_deref().expect("cursor tools help");
            assert!(help.contains("default tools"), "{help}");
            assert!(!help.contains("read-only"), "{help}");
        }
    }

    #[test]
    fn explicitly_empty_tools_do_not_warn_even_in_claude_readonly_mode() {
        let actual = subagent_findings("tools: []", AGENT_HOSTS);
        assert!(actual.is_empty(), "{actual:?}");
        let actual = subagent_findings("readonly: true\ntools: []", &["claude-code"]);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn background_warns_only_for_antigravity_under_default_selection() {
        let actual = subagent_findings("is_background: true", &[]);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["is_background", "antigravity"]);
    }

    #[test]
    fn warns_about_tools_that_can_break_claude_readonly() {
        for tool in [
            "Agent",
            "mcp__github__create_issue",
            "FutureTool",
            "PowerShell",
        ] {
            let actual = subagent_findings(
                &format!("readonly: true\ntools: [Read, {tool}]"),
                &["claude-code"],
            );
            assert_eq!(actual.len(), 1, "{tool}: {actual:?}");
            assert_finding(&actual[0], &WLC004, &["readonly", "claude-code", tool]);
        }
    }

    #[test]
    fn does_not_warn_about_risky_or_write_tools_without_claude_readonly() {
        for fields in [
            "tools: [Read, Write, Bash]",
            "tools: [Read, Write, Bash]\nreadonly: false",
        ] {
            let actual = subagent_findings(fields, &["claude-code"]);
            assert!(actual.is_empty(), "{fields}: {actual:?}");
        }
    }

    #[test]
    fn claude_readonly_with_only_non_writing_tools_is_silent() {
        let actual = subagent_findings("readonly: true\ntools: [Read, Grep]", &["claude-code"]);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn warns_when_claude_readonly_empties_the_tool_list() {
        let actual = subagent_findings("readonly: true\ntools: [Write]", &["claude-code"]);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC004, &["Write", "may refuse", "launch"]);
    }

    #[test]
    fn warns_only_about_write_removal_when_remaining_tools_are_non_writing() {
        let actual = subagent_findings("readonly: true\ntools: [Read, Write]", &["claude-code"]);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC004, &["readonly", "remov", "Write"]);
        assert!(!actual[0].message.contains("refuse"), "{actual:?}");
    }

    #[test]
    fn warns_separately_about_write_removal_and_remaining_risky_tools() {
        let actual = subagent_findings(
            "readonly: true\ntools: [Read, NotebookEdit, FutureTool, Write, Bash, Edit, Agent]",
            &["claude-code"],
        );
        assert_eq!(actual.len(), 2, "{actual:?}");
        let removal = actual
            .iter()
            .find(|finding| finding.message.contains("remov"))
            .expect("tool-removal finding");
        assert_finding(removal, &WLC004, &["readonly"]);
        let remaining = actual
            .iter()
            .find(|finding| finding.message.contains("Bash"))
            .expect("remaining-risk finding");
        assert_finding(remaining, &WLC004, &["readonly"]);
        for (finding, expected_tools) in [
            (removal, ["NotebookEdit", "Write", "Edit"]),
            (remaining, ["FutureTool", "Bash", "Agent"]),
        ] {
            let named_tools: Vec<_> = finding
                .message
                .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                .filter(|word| {
                    matches!(
                        *word,
                        "Read"
                            | "NotebookEdit"
                            | "Write"
                            | "Edit"
                            | "FutureTool"
                            | "Bash"
                            | "Agent"
                    )
                })
                .collect();
            assert_eq!(named_tools, expected_tools, "{finding:?}");
        }
    }

    #[test]
    fn top_level_skill_allowed_tools_warns_on_claude_but_not_agents_md() {
        let fields = "allowed_tools: [Read]";
        let actual = findings(
            &project(Skill, fields, &["claude-code", "agents-md"]),
            false,
        );
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["allowed_tools", "claude-code"]);
    }

    #[test]
    fn checks_only_the_selected_hosts_override() {
        let fields = "targets:\n  opencode:\n    allowed_tools: [Read]";
        for host in ["cursor", "opencode"] {
            let actual = findings(&project(Skill, fields, &[host]), false);
            assert!(actual.is_empty(), "{host}: {actual:?}");
        }
    }

    #[test]
    fn warns_about_a_known_key_in_an_unsupported_host_override() {
        let fields = "targets:\n  cursor:\n    allowed_tools: [Read]";
        let actual = findings(&project(Skill, fields, &["cursor"]), false);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["targets.cursor.allowed_tools"]);
    }

    #[test]
    fn claude_subagent_top_level_fields_are_unrepresented_in_an_override() {
        let fields = "targets:\n  claude-code:\n    tools: [Bash]\n    readonly: true";
        let actual = subagent_findings(fields, &["claude-code"]);
        assert_eq!(actual.len(), 2, "{actual:?}");
        for path in ["targets.claude-code.tools", "targets.claude-code.readonly"] {
            assert!(
                actual
                    .iter()
                    .any(|finding| { finding.rule() == &WLC003 && finding.message.contains(path) }),
                "missing override-position warning for {path}: {actual:?}"
            );
        }
    }

    #[test]
    fn dropping_a_subagent_does_not_warn_about_its_fields() {
        let actual = subagent_findings("tools: [Read]\nreadonly: true", &["agents-md"]);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn represented_runs_per_unit() {
        use crate::plugin::test_support::{collection_project, prose};
        let agent = prose(Subagent, "rev", "tools: [Read]\n", "Review.");
        let mut project = collection_project(
            std::path::Path::new("/tmp/represented-units"),
            &[("alpha", vec![agent])],
        );
        project.info.targets.supported = vec!["cursor".into()];
        for plugin in &mut project.collection.as_mut().unwrap().plugins {
            plugin.info.targets.supported = vec!["cursor".into()];
        }
        let found: Vec<Diagnostic> = super::check(&project)
            .into_iter()
            .filter(|d| d.rule() == &WLC003)
            .collect();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].plugin.as_deref(), Some("alpha"));
    }

    #[test]
    fn tools_not_enforced_plugin_subagent() {
        use crate::plugin::test_support::{collection_project, prose};
        let agent = prose(Subagent, "rev", "tools: [Read]\n", "Review.");
        let mut project = collection_project(
            std::path::Path::new("/tmp/represented-plugin-subagent"),
            &[("alpha", vec![agent])],
        );
        project.info.targets.supported = vec!["codex".into(), "opencode".into()];
        for plugin in &mut project.collection.as_mut().unwrap().plugins {
            plugin.info.targets.supported = vec!["codex".into(), "opencode".into()];
        }
        let found: Vec<Diagnostic> = super::check(&project)
            .into_iter()
            .filter(|d| d.rule() == &WLC003)
            .collect();
        assert_eq!(
            found.len(),
            2,
            "both codex Project and opencode Inline warn: {found:?}"
        );
        assert!(found.iter().all(|d| d.plugin.as_deref() == Some("alpha")));
        assert!(
            found.iter().any(|d| d.message.contains("codex")),
            "{found:?}"
        );
        assert!(
            found.iter().any(|d| d.message.contains("opencode")),
            "{found:?}"
        );
    }
}
