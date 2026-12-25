use super::*;
use crate::diag::Severity;
use crate::lint::field_test_support::project;
use crate::lint::run;
use weaft_hosts::kind::ArtifactKind;

const IMPORT: &str = "{%- import 'weaft/ops.j2' as ops -%}";
const TOOL_SWITCH: &str = r#"{{ "Read" if host.id == "claude-code" else "read" }}"#;
const MODEL_SWITCH: &str = r#"{{ "sonnet" if host.id == "claude-code" else "openai/gpt-5" }}"#;

#[test]
fn recommends_the_verified_tool_for_explicit_opt_in() {
    let mut project = project(ArtifactKind::Skill, "", &["claude-code", "opencode"]);
    for body in [
        TOOL_SWITCH,
        "Use `Read` to inspect the file.",
        r#"{% if host.id == "claude-code" %}`Read`{% else %}`read`{% endif %}"#,
    ] {
        project.artifacts[0].body = format!("{IMPORT}\n{body}");
        let findings: Vec<_> = run(&project, true, &|_| true)
            .into_iter()
            .filter(|finding| finding.rule() == &rules::WLT007)
            .collect();
        assert_eq!(findings.len(), 1, "{body}");
        assert_eq!(findings[0].severity, Severity::Warning);
        assert!(
            findings[0]
                .help
                .as_deref()
                .unwrap()
                .contains("tool(\"read_file\")")
        );
    }
}

#[test]
fn recommends_model_when_both_values_match_the_resolved_profile() {
    let mut project = project(
        ArtifactKind::Subagent,
        "model_tier: standard",
        &["claude-code", "opencode"],
    );
    project.info.model_profiles = yaml_serde::from_str(
        "standard:\n  claude-code: { model: sonnet }\n  opencode: { model: openai/gpt-5 }\n",
    )
    .unwrap();
    project.artifacts[0].body = format!("{IMPORT}\n{MODEL_SWITCH}");
    let findings = check(&project);
    assert_eq!(findings.len(), 1);
    assert!(findings[0].help.as_deref().unwrap().contains("model()"));

    project.artifacts[0].body = format!("{IMPORT}\n{}", MODEL_SWITCH.replace("sonnet", "opus"));
    assert!(check(&project).is_empty());
}

#[test]
fn ignores_legacy_sources_unverified_replacements_and_inactive_snippets() {
    let mut project = project(ArtifactKind::Skill, "", &["claude-code", "opencode"]);
    for body in [
        TOOL_SWITCH.to_owned(),
        format!("{{# {IMPORT} #}} {TOOL_SWITCH}"),
        format!("{IMPORT}\n{{# {TOOL_SWITCH} #}}"),
        format!("{IMPORT}\nMalformed `Read"),
        format!("{IMPORT}\n{{% raw %}}{TOOL_SWITCH}{{% endraw %}}"),
        format!(r#"{IMPORT} {{% if host.id == "claude-code" %}} Different workflow {{% endif %}}"#),
        format!(r#"{IMPORT} {{{{ "Read" if host.id == "claude-code" else "edit" }}}}"#),
    ] {
        project.artifacts[0].body = body;
        assert!(check(&project).is_empty(), "{}", project.artifacts[0].body);
    }
    project.info.targets.supported.push("agents-md".into());
    project.artifacts[0].body = format!("{IMPORT}\n{TOOL_SWITCH}");
    assert!(check(&project).is_empty());
}

// BEGIN SGO-175 TEMPLATE IMPORTS TESTS
#[test]
fn wlt007_activates_from_template_imports() {
    let mut project = project(ArtifactKind::Skill, "", &["claude-code", "opencode"]);
    project.artifacts[0].body = TOOL_SWITCH.to_owned();
    let targets = project.info.targets.clone();
    for (declaration, expected) in [
        (
            "template_imports:\n  - {from: weaft/ops.j2, names: [confirm]}\n",
            1,
        ),
        (
            "template_imports:\n  - {from: fragments/a.j2, names: [x]}\n",
            0,
        ),
        ("", 0),
    ] {
        project.info = crate::ir::ProjectInfo {
            targets: targets.clone(),
            ..yaml_serde::from_str(&format!("name: demo\nversion: '0.1.0'\n{declaration}")).unwrap()
        };
        let findings: Vec<_> = run(&project, true, &|_| true)
            .into_iter()
            .filter(|finding| finding.rule() == &rules::WLT007)
            .collect();
        assert_eq!(findings.len(), expected, "{declaration}");
        if expected == 1 {
            assert!(
                findings[0]
                    .help
                    .as_deref()
                    .unwrap()
                    .contains("tool(\"read_file\")")
            );
        }
    }
}
// END SGO-175 TEMPLATE IMPORTS TESTS
