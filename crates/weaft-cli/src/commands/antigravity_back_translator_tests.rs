use super::{
    HOST, PLUGIN_FILE, POLICY_FILE, ROLE, ROLE_FILE, STAGING_HOST, STAGING_TARGET, compile,
};
use std::fs;
use weaft_core::diag::{Diagnostic, FieldPath};
use weaft_core::ir::{Artifact, Project};
use weaft_core::params;
use weaft_core::pipeline::map::map_fields;
use weaft_core::pipeline::overrides;
use weaft_core::pipeline::resolve::{Scope, resolve};
use weaft_hosts::capability::PluginDisposition;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC018;
use weaft_targets::Target;
use weaft_targets::antigravity::Antigravity;

const AUTHORED: &str = r"---
name: pipeline-back-translator
description: Return the translated document to the caller.
tools: [Read, SendMessage]
main_agent: false
targets:
  antigravity:
    model: inherit
    tools: [read_file, send_message]
    command_execution_policy: 'off'
    inherit_customizations: false
    inherit_mcp: false
---
Return the translated document.
";

fn fixture(source: &str) -> (tempfile::TempDir, Project) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(
        root.join("weaft.yaml"),
        "name: fixture\nversion: 0.0.0\nparameters:\n  t3:\n    type: bool\n    default: false\n",
    )
    .unwrap();
    fs::create_dir(root.join("agents")).unwrap();
    fs::write(root.join("agents").join(format!("{ROLE}.md")), source).unwrap();
    let project = weaft_core::parse::load_project(root).unwrap();
    (directory, project)
}

fn view(project: &Project, artifact: &Artifact) -> overrides::OverrideView {
    let declarations = &project.info.parameters;
    let values = params::resolve(declarations, &[]).unwrap();
    overrides::select(artifact, HOST, declarations, &values).unwrap()
}

fn asserts_denial(target: &dyn Target, project: &Project, path: &FieldPath) {
    let artifact = &project.artifacts[0];
    let diagnostics = target.preflight(artifact, &view(project, artifact));
    let advisory = Diagnostic::warning(&WLC018, "matching authored leaf")
        .with_artifact(ArtifactKind::Subagent, ROLE)
        .with_host(HOST)
        .with_project_source(&artifact.source_path, &project.root)
        .with_leaf(path.clone());

    assert!(
        diagnostics.into_iter().any(|finding| {
            finding.rule() == &WLC018
                && finding.is_error()
                && finding
                    .with_project_source(&artifact.source_path, &project.root)
                    .replaces(&advisory)
        }),
        "expected a mandatory WLC018 rejection at `{path}`"
    );
}

#[test]
fn approved_profile_is_child_only_and_only_staged() {
    let (_directory, project) = fixture(AUTHORED);
    let artifact = &project.artifacts[0];
    let view = view(&project, artifact);
    assert!(STAGING_TARGET.preflight(artifact, &view).is_empty());

    let resolved = resolve(
        artifact,
        &STAGING_HOST,
        Scope::Package {
            plugin: Some("mz-research-pipe"),
        },
    );
    let mapped = map_fields(
        &resolved,
        artifact,
        &view,
        STAGING_TARGET.field_transforms(),
    );
    let framed = STAGING_TARGET.frame_artifact(&resolved, mapped, &artifact.body);
    let (_installed_directory, installed) = fixture(&framed);
    let fields = &installed.artifacts[0].frontmatter.fields;
    assert_eq!(fields.get("subagent"), Some(&true.into()));
    assert_eq!(fields.get("mainAgent"), Some(&false.into()));
    assert_eq!(fields.get("inheritCustomizations"), Some(&false.into()));
    assert_eq!(fields.get("inheritMcp"), Some(&false.into()));
    assert_eq!(fields.get("commandExecutionPolicy"), Some(&"off".into()));
    assert_eq!(
        fields.get("tools"),
        Some(&vec!["read_file", "send_message"].into())
    );

    let ordinary = Antigravity.capabilities();
    assert!(!ordinary.agent_supports_tools);
    assert!(matches!(
        ordinary
            .kinds
            .get(ArtifactKind::Subagent)
            .plugin
            .disposition,
        PluginDisposition::Drop
    ));
    asserts_denial(&Antigravity, &project, &FieldPath::top_level("tools"));
}

#[test]
fn rejects_changes_to_the_approved_permission_profile() {
    for (original, changed, path) in [
        (
            "tools: [Read, SendMessage]",
            "tools: [Read, SendMessage, Bash]",
            FieldPath::top_level("tools"),
        ),
        (
            "tools: [Read, SendMessage]",
            "tools: [Read]",
            FieldPath::top_level("tools"),
        ),
        (
            "tools: [read_file, send_message]",
            "tools: [read_file, send_message, run_command]",
            FieldPath::override_leaf(HOST, None, "tools"),
        ),
        (
            "main_agent: false",
            "main_agent: true",
            FieldPath::top_level("main_agent"),
        ),
        (
            "main_agent: false",
            "main_agent: false\nreadonly: true",
            FieldPath::top_level("readonly"),
        ),
        (
            "command_execution_policy: 'off'",
            "command_execution_policy: 'auto'",
            FieldPath::override_leaf(HOST, None, "command_execution_policy"),
        ),
        (
            "inherit_customizations: false",
            "inherit_customizations: true",
            FieldPath::override_leaf(HOST, None, "inherit_customizations"),
        ),
        (
            "inherit_mcp: false",
            "inherit_mcp: true",
            FieldPath::override_leaf(HOST, None, "inherit_mcp"),
        ),
        (
            "inherit_mcp: false",
            "inherit_mcp: false\n    when:\n      t3:\n        inherit_mcp: true",
            FieldPath::override_leaf(HOST, Some("t3"), "inherit_mcp"),
        ),
        (
            "inherit_mcp: false",
            "inherit_mcp: false\n    subagent: true",
            FieldPath::override_leaf(HOST, None, "subagent"),
        ),
    ] {
        let (_directory, project) = fixture(&AUTHORED.replace(original, changed));
        asserts_denial(&STAGING_TARGET, &project, &path);
    }
}

#[test]
fn a_matching_authored_profile_does_not_authorize_another_source() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    fs::write(
        root.join("weaft.yaml"),
        "name: mozg-pipelines\nversion: 0.0.0\nplugins_dir: plugins\nparameters:\n  t3:\n    type: bool\n    default: false\n",
    )
    .unwrap();
    for (relative, contents) in [
        (PLUGIN_FILE, "version: 0.0.0\n"),
        (ROLE_FILE, AUTHORED),
        (POLICY_FILE, "Read this policy before translating.\n"),
    ] {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    let project = weaft_core::parse::load_project(&root).unwrap();
    let error = compile(project, false).unwrap_err();
    assert_eq!(
        error.to_string(),
        "weaft.yaml does not match the approved fingerprint"
    );
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn wrong_runtime_is_refused_before_any_output_is_created() {
    use super::{Args, run};
    use std::path::Path;

    let directory = tempfile::tempdir().unwrap();
    let runtime = directory.path().join("agy");
    let out = directory.path().join("stage");
    fs::write(&runtime, "not the pinned Antigravity executable").unwrap();
    let error = run(
        Path::new("unused-manifest"),
        &Args {
            agy: runtime,
            out: out.clone(),
            t3: false,
        },
    )
    .unwrap_err();

    assert!(error.to_string().contains("qualified 1.6.1 runtime"));
    assert!(!out.exists());
}
