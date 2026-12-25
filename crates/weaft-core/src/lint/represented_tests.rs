use crate::lint::test_support::{
    AGENT_HOSTS, assert_finding, findings, project, subagent_findings,
};
use weaft_hosts::kind::ArtifactKind::Skill;
use weaft_hosts::rules::{WLC003, WLC004};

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
fn uses_effective_artifact_targets_for_readonly() {
    let actual = subagent_findings(
        "readonly: true\ntargets:\n  supported: [cursor]",
        &["claude-code", "cursor", "opencode"],
    );
    assert!(actual.is_empty(), "{actual:?}");
}

#[test]
fn background_warns_only_for_antigravity() {
    assert!(subagent_findings("is_background: true", &[]).is_empty());
    let actual = subagent_findings("is_background: true", &weaft_hosts::capability::known_ids());
    assert_eq!(actual.len(), 1, "{actual:?}");
    assert_finding(&actual[0], &WLC003, &["is_background", "antigravity"]);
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
fn dropping_a_subagent_does_not_warn_about_its_fields() {
    let actual = subagent_findings("tools: [Read]\nreadonly: true", &["agents-md"]);
    assert!(actual.is_empty(), "{actual:?}");
}
