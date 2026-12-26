use crate::diag::{Diagnostic, Severity};
use crate::ir::Artifact;
use crate::lint::test_support::{findings, project};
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
        ("maxTurns: 3", "maxTurns"),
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
fn lints_unknown_command_fields() {
    let actual = findings(&project(Command, "extra: true", &["claude-code"]), false);
    assert_eq!(actual.len(), 1, "{actual:?}");
    assert_eq!(actual[0].rule(), &WLC005, "{actual:?}");
}

#[test]
fn does_not_lint_extra_fields_on_merged_instructions() {
    let actual = findings(&project(Instruction, "extra: true", &["agents-md"]), false);
    assert!(actual.is_empty(), "{actual:?}");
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
                actual
                    .iter()
                    .any(|finding| { finding.rule() == &WLC005 && finding.message.contains(key) }),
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
            actual
                .iter()
                .any(|finding| { finding.rule() == rule && finding.severity == Severity::Warning }),
            "expected {rule} at warning level: {actual:?}",
        );
    }
}
