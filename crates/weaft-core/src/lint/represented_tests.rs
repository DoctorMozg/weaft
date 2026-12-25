use crate::diag::{Diagnostic, FieldPath};
use crate::lint::drop_guarded_advisories;
use crate::lint::field_test_support::{findings, project};
use weaft_hosts::kind::ArtifactKind::{Skill, Subagent};
use weaft_hosts::rules::{Rule, WLC003, WLC004, WLC018};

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
fn claude_target_tools_override_silences_null_top_level_tools() {
    let actual = subagent_findings(
        "tools: null\ntargets:\n  claude-code:\n    tools: [Read]",
        &["claude-code"],
    );
    // ADR-0031 §3: Claude Code reads `targets.claude-code.tools` before the top-level list.
    assert!(actual.is_empty(), "{actual:?}");
}

/// ADR-0032 D6: a guard replaces only its own file's advisory, even when a same-named
/// subagent elsewhere reports the same top-level leaf with the same short context.
#[test]
fn a_guard_replaces_only_the_advisory_from_its_own_source() {
    let mut project = project(Subagent, "readonly: true", &["antigravity"]);
    let mut second = project.artifacts[0].clone();
    second.source_path = project.root.join("second.md");
    project.artifacts.push(second);
    let advisories = findings(&project, false);
    assert_eq!(advisories.len(), 2, "{advisories:?}");
    let guard = |file: &str| {
        Diagnostic::error(
            &WLC018,
            "cannot represent the authored `readonly` restriction",
        )
        .with_artifact(Subagent, "example")
        .with_host("antigravity")
        .guarding(FieldPath::top_level("readonly"))
        .with_project_source(&project.root.join(file), &project.root)
    };
    for (guarded, kept) in [
        (&["example.md"][..], 1),
        (&["second.md"], 1),
        (&["example.md", "second.md"], 0),
    ] {
        let mut all = advisories.clone();
        all.extend(guarded.iter().map(|file| guard(file)));
        drop_guarded_advisories(&mut all);
        let left = all.iter().filter(|d| d.rule() == &WLC003).count();
        assert_eq!(left, kept, "{guarded:?}: {all:?}");
    }
}

#[test]
fn guard_filter_preserves_unmatched_findings_in_order() {
    let root = std::path::Path::new("project");
    let source = root.join("example.md");
    let leaf = FieldPath::override_leaf("antigravity", None, "readonly");
    let advisory = |message| {
        Diagnostic::warning(&WLC003, message)
            .with_artifact(Subagent, "example")
            .with_field(Some("antigravity"), "readonly")
            .with_plugin(Some("checks"))
            .with_source_identity(&source, root)
            .with_leaf(leaf.clone())
    };
    let guard = Diagnostic::error(&WLC018, "guard")
        .with_artifact(Subagent, "example")
        .with_host("antigravity")
        .with_plugin(Some("checks"))
        .with_project_source(&source, root)
        .guarding(leaf.clone());
    let mut relaxed = guard.clone();
    relaxed.severity = crate::diag::Severity::Warning;
    relaxed.message = "relaxed guard".to_owned();
    let messages = |all: &[Diagnostic]| -> Vec<String> {
        all.iter().map(|finding| finding.message.clone()).collect()
    };
    let mut unguarded = vec![advisory("first"), relaxed, advisory("last")];
    let before = messages(&unguarded);
    drop_guarded_advisories(&mut unguarded);
    assert_eq!(messages(&unguarded), before);

    let mut interleaved = vec![
        advisory("other host").with_host("claude-code"),
        advisory("covered before guard"),
        advisory("other plugin").with_plugin(Some("other")),
        advisory("other source").with_source_identity(&root.join("other.md"), root),
        guard,
        advisory("other kind").with_artifact(Skill, "example"),
        advisory("covered after guard"),
        advisory("other artifact").with_artifact(Subagent, "other"),
        advisory("other leaf").with_leaf(FieldPath::override_leaf(
            "antigravity",
            Some("fast"),
            "readonly",
        )),
    ];
    drop_guarded_advisories(&mut interleaved);
    assert_eq!(
        messages(&interleaved),
        [
            "other host",
            "other plugin",
            "other source",
            "guard",
            "other kind",
            "other artifact",
            "other leaf"
        ]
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

const TOOLS_HELP: &str =
    "The host uses its default tools. The authored tool allowlist is not enforced.";

fn texts(findings: &[Diagnostic]) -> Vec<(&str, Option<&str>)> {
    findings
        .iter()
        .map(|finding| (finding.message.as_str(), finding.help.as_deref()))
        .collect()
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
fn background_warns_only_for_antigravity() {
    assert!(subagent_findings("is_background: true", &[]).is_empty());
    let actual = subagent_findings("is_background: true", &weaft_hosts::capability::known_ids());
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
                    "Read" | "NotebookEdit" | "Write" | "Edit" | "FutureTool" | "Bash" | "Agent"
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

#[test]
fn dropping_a_subagent_does_not_warn_about_its_fields() {
    let actual = subagent_findings("tools: [Read]\nreadonly: true", &["agents-md"]);
    assert!(actual.is_empty(), "{actual:?}");
}

#[test]
fn represented_runs_per_unit() {
    use crate::test_support::{collection_project, prose};
    let agent = prose(Subagent, "rev", "tools: [Read]\n", "Review.");
    let mut project = collection_project(
        std::path::Path::new("/tmp/represented-units"),
        &[("alpha", vec![agent])],
    );
    project.info.targets.supported = vec!["cursor".into()];
    for plugin in &mut project.collection.as_mut().unwrap().plugins {
        plugin.info.targets.supported = vec!["cursor".into()];
    }
    let found: Vec<Diagnostic> = super::super::field_findings(
        &project,
        &|_| true,
        (&super::super::registered_host, &Default::default()),
        |unit, artifact| {
            super::check_artifact_for_hosts(
                unit,
                artifact,
                (&super::super::registered_host, &Default::default()),
                |_| true,
            )
        },
    )
    .into_iter()
    .filter(|d| d.rule() == &WLC003)
    .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].plugin.as_deref(), Some("alpha"));
}

#[test]
fn tools_not_enforced_plugin_subagent() {
    use crate::test_support::{collection_project, prose};
    let agent = prose(Subagent, "rev", "tools: [Read]\n", "Review.");
    let mut project = collection_project(
        std::path::Path::new("/tmp/represented-plugin-subagent"),
        &[("alpha", vec![agent])],
    );
    project.info.targets.supported = vec!["codex".into(), "opencode".into()];
    for plugin in &mut project.collection.as_mut().unwrap().plugins {
        plugin.info.targets.supported = vec!["codex".into(), "opencode".into()];
    }
    let found: Vec<Diagnostic> = super::super::field_findings(
        &project,
        &|_| true,
        (&super::super::registered_host, &Default::default()),
        |unit, artifact| {
            super::check_artifact_for_hosts(
                unit,
                artifact,
                (&super::super::registered_host, &Default::default()),
                |_| true,
            )
        },
    )
    .into_iter()
    .filter(|d| d.rule() == &WLC003)
    .collect();
    assert!(found.iter().all(|d| d.plugin.as_deref() == Some("alpha")));
    for (host, field) in [
        ("codex", "tools"),
        ("opencode", "tools"),
        ("codex", "description"),
    ] {
        assert_eq!(
            found
                .iter()
                .filter(|d| d.field_covers(Some(host), field))
                .count(),
            1,
            "{host} {field}: {found:?}"
        );
    }
    assert_eq!(found.len(), 3, "{found:?}");
}
