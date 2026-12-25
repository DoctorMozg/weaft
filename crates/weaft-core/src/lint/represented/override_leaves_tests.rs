use crate::lint::test_support::{assert_finding, findings, project, subagent_findings};
use weaft_hosts::kind::ArtifactKind::Skill;
use weaft_hosts::rules::WLC003;

#[test]
fn claude_target_tools_override_silences_null_top_level_tools() {
    let actual = subagent_findings(
        "tools: null\ntargets:\n  claude-code:\n    tools: [Read]",
        &["claude-code"],
    );
    // ADR-0031 §3: Claude Code reads `targets.claude-code.tools` before the top-level list.
    assert!(actual.is_empty(), "{actual:?}");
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
    // ADR-0031 §3: the tools override is read; only `readonly` stays unrepresented there.
    assert_eq!(actual.len(), 1, "{actual:?}");
    let path = "targets.claude-code.readonly";
    assert!(
        actual
            .iter()
            .any(|finding| { finding.rule() == &WLC003 && finding.message.contains(path) }),
        "missing override-position warning for {path}: {actual:?}"
    );
}
