use super::*;
use crate::ir::Artifact;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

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
    let mut project = crate::lint::test_support::project(ArtifactKind::Skill, "", &[]);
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
    use crate::test_support::{collection_project, prose};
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
    use crate::test_support::{collection_project, prose};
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
