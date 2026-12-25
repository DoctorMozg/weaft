//! Snapshot tests proving capability-aware compilation: one source artifact compiled to
//! two targets must differ *meaningfully* (the launch demo and the subagent demo).
//!
//! These helpers drive the generic v2 pipeline directly — find the kind-tagged
//! artifact, then `resolve → render → map_fields → frame_artifact → emit_artifact` — exactly
//! as the build driver does. The `.snap` files pin the current rendered output byte for byte.

mod dispatch_contract;
mod host_specific_output;
mod template_newlines_and_goldens;

use std::fs;

use std::path::PathBuf;

use weaft_core::ir::Artifact;

use weaft_core::params::{self, ParamValues};

use weaft_core::parse;

use weaft_core::pipeline::map::map_fields;

use weaft_core::pipeline::overrides::select;

use weaft_core::pipeline::resolve::{Scope, resolve};

use weaft_core::render::{self, RenderCtx};

use weaft_hosts::capability::{AGENTS_MD, HostCapabilities};

use weaft_hosts::kind::ArtifactKind;

use weaft_targets::target_by_id;

fn example_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart")
}

fn project() -> weaft_core::ir::Project {
    parse::load_project(&example_root()).expect("load quickstart project")
}

/// Resolve declared parameter defaults, as `weaft build` does.
fn defaults(project: &weaft_core::ir::Project) -> ParamValues {
    params::resolve(&project.info.parameters, &[]).unwrap()
}

/// Find the artifact of `kind` named `name` in the parsed project.
fn find_artifact<'a>(
    project: &'a weaft_core::ir::Project,
    kind: ArtifactKind,
    name: &str,
) -> &'a Artifact {
    project
        .artifacts
        .iter()
        .find(|a| a.kind == kind && a.frontmatter.name == name)
        .unwrap_or_else(|| panic!("{kind:?} artifact `{name}` must exist"))
}

/// Drive the generic pipeline for one artifact on one target and return the emitted file's text.
/// Mirrors the build driver: resolve → render → `map_fields` → `frame_artifact` →
/// `emit_artifact`.
fn compile_artifact(target_id: &str, kind: ArtifactKind, name: &str) -> String {
    compile_project_artifact(&project(), target_id, kind, name)
}

fn compile_project_artifact(
    project: &weaft_core::ir::Project,
    target_id: &str,
    kind: ArtifactKind,
    name: &str,
) -> String {
    let target = target_by_id(target_id).expect("target exists");
    let host = target.capabilities();
    let artifact = find_artifact(project, kind, name);
    let resolved = resolve(artifact, host, Scope::Project);
    let body = render_project_artifact(project, artifact, host);
    let view = select(
        artifact,
        host.id,
        &project.info.parameters,
        &defaults(project),
    )
    .unwrap();
    let mapped = map_fields(&resolved, artifact, &view, target.field_transforms());
    let framed = target.frame_artifact(&resolved, mapped, &body);
    let file = target.emit_artifact(&resolved, &artifact.frontmatter.name, framed);
    String::from_utf8(file.contents).unwrap()
}

fn render_project_artifact(
    project: &weaft_core::ir::Project,
    artifact: &Artifact,
    host: &HostCapabilities,
) -> String {
    let params = defaults(project);
    let ctx = RenderCtx::for_unit(project.units()[0], host, &params);
    render::render(artifact, &ctx).unwrap()
}

/// Render + emit a skill for a target and return the primary file's text.
fn skill_output(target_id: &str, skill_name: &str) -> String {
    compile_artifact(target_id, ArtifactKind::Skill, skill_name)
}

/// Render + emit a subagent for a target and return the primary file's text.
fn agent_output(target_id: &str, agent_name: &str) -> String {
    compile_artifact(target_id, ArtifactKind::Subagent, agent_name)
}

fn newline_fixture(
    body: &str,
    includes: &[(&str, &str)],
) -> (tempfile::TempDir, weaft_core::ir::Project) {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    fs::write(
        root.join("weaft.yaml"),
        "name: newline-fixture\nversion: 0.1.0\n",
    )
    .unwrap();
    let skill = root.join("skills/newlines");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        format!("---\nname: newlines\ndescription: Newline fixture.\n---\n{body}"),
    )
    .unwrap();
    for (path, contents) in includes {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }

    let project = parse::load_project(root).unwrap();
    (scratch, project)
}

fn describe_dispatch_error(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        text.push('\n');
        text.push_str(&error.to_string());
        cause = error.source();
    }
    text
}
