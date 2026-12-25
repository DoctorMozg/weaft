use crate::diag::Diagnostic;
use crate::lint::test_support::{AGENT_HOSTS, assert_finding, subagent_findings};
use weaft_hosts::rules::{WLC003, WLC004};

const TOOLS_HELP: &str =
    "The host uses its default tools. The authored tool allowlist is not enforced.";

fn texts(findings: &[Diagnostic]) -> Vec<(&str, Option<&str>)> {
    findings
        .iter()
        .map(|finding| (finding.message.as_str(), finding.help.as_deref()))
        .collect()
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
fn help_describes_the_restrictions_each_host_keeps() {
    let actual = subagent_findings("tools: [Read]\nreadonly: true", &["cursor", "codex"]);
    assert!(actual.iter().all(|finding| finding.rule() == &WLC003));
    let cursor_help = format!("{TOOLS_HELP} Read-only mode remains active.");
    let codex_help = format!("{TOOLS_HELP} The read-only restriction is not enforced.");
    assert_eq!(
        texts(&actual),
        [
            (
                "weaft does not emit the authored `tools` field for `cursor`",
                Some(cursor_help.as_str()),
            ),
            (
                "weaft does not emit the authored `readonly` field for `codex`",
                Some(codex_help.as_str()),
            ),
            (
                "weaft does not emit the authored `tools` field for `codex`",
                Some(codex_help.as_str()),
            ),
        ],
    );
}

#[test]
fn codex_tools_help_explains_the_lost_allowlist_with_tools_only() {
    let actual = subagent_findings("tools: [Read]", &["codex"]);
    assert_eq!(
        texts(&actual),
        [(
            "weaft does not emit the authored `tools` field for `codex`",
            Some(TOOLS_HELP),
        )],
    );
    assert_eq!(actual[0].rule(), &WLC003);
}

#[test]
fn cursor_tools_help_without_readonly_names_only_the_default_tools() {
    for fields in ["tools: [Read]", "tools: [Read]\nreadonly: false"] {
        let actual = subagent_findings(fields, &["cursor"]);
        assert_eq!(
            texts(&actual),
            [(
                "weaft does not emit the authored `tools` field for `cursor`",
                Some(TOOLS_HELP),
            )],
            "{fields}",
        );
        assert_eq!(actual[0].rule(), &WLC003, "{fields}");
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
                    "Read" | "NotebookEdit" | "Write" | "Edit" | "FutureTool" | "Bash" | "Agent"
                )
            })
            .collect();
        assert_eq!(named_tools, expected_tools, "{finding:?}");
    }
}
