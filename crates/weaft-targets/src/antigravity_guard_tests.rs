//! The Antigravity guard reads the authored `targets.antigravity` block, whatever view it is given.

use crate::registry::target_by_id;
use crate::target::Target;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Artifact, Project, ProjectInfo};
use weaft_core::params;
use weaft_core::pipeline::overrides::{OverrideView, select};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

const FLAT_BOOLS: &str = "parameters:\n  fast: {type: bool, default: false}\n  deep: {type: bool, default: false}\n  quick: {type: bool, default: false}\n  tone: {type: string, default: calm}\n";

const CLAUDE_AND_ANTIGRAVITY: &str = "targets: {supported: [claude-code, antigravity]}\n";

const PARAMS: &str =
    "parameters:\n  fast: {type: bool, default: true}\n  slow: {type: bool, default: false}\n";

/// A flat project with one subagent per `(name, fields)` pair, in the given order.
fn flat_project(manifest: &str, agents: &[(&str, &str)]) -> Project {
    let info: ProjectInfo =
        yaml_serde::from_str(&format!("name: fixture\nversion: 0.1.0\n{manifest}")).unwrap();
    let artifacts = agents
        .iter()
        .map(|(name, fields)| Artifact {
            kind: ArtifactKind::Subagent,
            frontmatter: yaml_serde::from_str(&format!(
                "name: {name}\ndescription: Reviews files.\n{fields}"
            ))
            .unwrap(),
            body: "Review files.".to_owned(),
            source_path: format!("agents/{name}.md").into(),
        })
        .collect();
    Project {
        info,
        artifacts,
        root: "fixture".into(),
        collection: None,
        warnings: Vec::new(),
    }
}

fn artifact<'a>(project: &'a Project, name: &str) -> &'a Artifact {
    project
        .artifacts
        .iter()
        .find(|artifact| artifact.frontmatter.name == name)
        .unwrap_or_else(|| panic!("no artifact named {name}"))
}

/// Select the override view for an artifact of the flat project with `--param` style overrides.
fn select_flat(
    project: &Project,
    name: &str,
    host: &str,
    overrides: &[(&str, &str)],
) -> Result<OverrideView, Vec<Diagnostic>> {
    let declared = &project.info.parameters;
    let overrides: Vec<(String, String)> = overrides
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    let params = params::resolve(declared, &overrides).unwrap();
    select(artifact(project, name), host, declared, &params)
}

fn view(result: Result<OverrideView, Vec<Diagnostic>>) -> OverrideView {
    result.unwrap_or_else(|errors| panic!("expected a valid override view, got {errors:?}"))
}

fn assert_metadata_guard_paths(
    target: &dyn Target,
    agent: &Artifact,
    view: &OverrideView,
    paths: &[&str],
) {
    let findings = target.preflight(agent, view);
    assert_eq!(findings.len(), paths.len(), "{findings:?}");
    for path in paths {
        assert_eq!(
            findings
                .iter()
                .filter(|finding| {
                    finding.rule().code() == "WLC018"
                        && finding.message.contains(&format!("`{path}`"))
                })
                .count(),
            1,
            "{findings:?}"
        );
    }
    assert!(target.validate_artifact(agent, view).is_err());
}

#[test]
fn conditional_restrictions_are_checked_with_empty_or_foreign_views() {
    let project = flat_project(
        &format!("targets: {{supported: [antigravity, codex]}}\n{FLAT_BOOLS}"),
        &[(
            "reviewer",
            "targets:\n  antigravity:\n    when:\n      fast: {tools: [Read], inheritMcp: false}\n  codex: {model: gpt-6.2-sol}\n",
        )],
    );
    let agent = artifact(&project, "reviewer");
    let target = target_by_id("antigravity").unwrap();
    let foreign = view(select_flat(&project, "reviewer", "codex", &[]));
    let inactive = view(select_flat(&project, "reviewer", "antigravity", &[]));
    let active = view(select_flat(
        &project,
        "reviewer",
        "antigravity",
        &[("fast", "true")],
    ));
    for overrides in [OverrideView::empty(), foreign, inactive, active] {
        let findings = target.preflight(agent, &overrides);
        assert_eq!(findings.len(), 2, "{findings:?}");
        for key in ["tools", "inheritMcp"] {
            assert!(
                findings.iter().any(|finding| {
                    finding.rule() == &rules::WLC018
                        && finding
                            .message
                            .contains(&format!("targets.antigravity.when.fast.{key}"))
                }),
                "{findings:?}"
            );
        }
        let error = target
            .validate_artifact(agent, &overrides)
            .expect_err("closed keys must be rejected");
        assert!(
            error.to_string().contains("targets.antigravity.when.fast"),
            "{error}"
        );
    }
}

#[test]
fn guard_requires_matching_host_path_and_value_for_metadata() {
    let project = flat_project(
        &format!("{CLAUDE_AND_ANTIGRAVITY}{PARAMS}"),
        &[
            (
                "alpha",
                "targets:\n  antigravity: {model: gemini-3-flash, when: {fast: {description: Conditional.}}}\n  claude-code: {model: gemini-3-flash, when: {fast: {description: Conditional.}}}\n",
            ),
            ("beta", ""),
            (
                "gamma",
                "targets:\n  antigravity: {model: gemini-3-flash, when: {fast: {description: Stale.}, slow: {description: Conditional.}}}\n",
            ),
        ],
    );
    let agent = &project.artifacts[0];
    let clean = &project.artifacts[1];
    assert_eq!(agent.frontmatter.name, "alpha");
    let target = target_by_id("antigravity").unwrap();
    for selector in ["false", "true"] {
        let declared = &project.info.parameters;
        let params = params::resolve(declared, &[("fast".into(), selector.into())]).unwrap();
        let matching = select(agent, "antigravity", declared, &params).unwrap();
        assert!(target.preflight(agent, &matching).is_empty());
        assert!(target.validate_artifact(agent, &matching).is_ok());
        let foreign = select(agent, "claude-code", declared, &params).unwrap();
        assert!(target.preflight(clean, &foreign).is_empty());
        assert!(target.validate_artifact(clean, &foreign).is_ok());
        for view in [OverrideView::empty(), foreign] {
            assert_metadata_guard_paths(
                target,
                agent,
                &view,
                &[
                    "targets.antigravity.model",
                    "targets.antigravity.when.fast.description",
                ],
            );
        }
        let stale = select(&project.artifacts[2], "antigravity", declared, &params).unwrap();
        assert_metadata_guard_paths(
            target,
            agent,
            &stale,
            &["targets.antigravity.when.fast.description"],
        );
    }
}
