//! Fixtures shared by the render tests.

use crate::ir::{Artifact, ArtifactMeta, Project, ProjectInfo, Targets};
use crate::params::{self, ParamValues};
use crate::render::{RenderCtx, render};
use crate::test_support::Tree;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;

pub(crate) fn fixture(
    kind: ArtifactKind,
    name: &str,
    body: &str,
    source_path: impl Into<PathBuf>,
) -> Artifact {
    Artifact {
        kind,
        frontmatter: ArtifactMeta {
            name: name.into(),
            description: "d".into(),
            targets: Targets::default(),
            kind_override: None,
            when: None,
            fields: BTreeMap::new(),
        },
        body: body.into(),
        source_path: source_path.into(),
    }
}

pub(crate) fn skill(body: &str) -> Artifact {
    fixture(ArtifactKind::Skill, "demo", body, "demo.md")
}

pub(crate) fn project() -> ProjectInfo {
    ProjectInfo {
        name: "proj".into(),
        version: "0.1.0".into(),
        description: String::new(),
        meta: Default::default(),
        targets: Targets::default(),
        parameters: BTreeMap::new(),
        model_profiles: BTreeMap::new(),
        template_imports: Vec::new(),
        shared_resources: Vec::new(),
        settings: None,
        mcp_servers: BTreeMap::new(),
        ignore: Vec::new(),
        plugin: None,
        lint: None,
        plugins_dir: None,
        marketplace: None,
    }
}

pub(super) fn newline_fixture(body: &str, includes: &[(&str, &str)]) -> (Tree, Project) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let tag = format!("newline-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let tree = Tree::new(&tag, "");
    tree.file("weaft.yaml", "name: newline-fixture\nversion: 0.1.0\n");
    tree.file(
        "skills/newlines/SKILL.md",
        &format!("---\nname: newlines\ndescription: Newline fixture.\n---\n{body}"),
    );
    for (path, contents) in includes {
        tree.file(path, contents);
    }
    let project = tree.load().unwrap();
    (tree, project)
}

pub(super) fn find_artifact<'a>(
    project: &'a Project,
    kind: ArtifactKind,
    name: &str,
) -> &'a Artifact {
    project
        .artifacts
        .iter()
        .find(|a| a.kind == kind && a.frontmatter.name == name)
        .unwrap_or_else(|| panic!("{kind:?} artifact `{name}` must exist"))
}

pub(super) fn defaults(project: &Project) -> ParamValues {
    params::resolve(&project.info.parameters, &[]).unwrap()
}

pub(super) fn render_project_artifact(
    project: &Project,
    artifact: &Artifact,
    host: &HostCapabilities,
) -> String {
    let params = defaults(project);
    let ctx = RenderCtx::for_unit(project.units()[0], host, &params);
    render(artifact, &ctx).unwrap()
}

pub(super) fn describe_dispatch_error(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        text.push('\n');
        text.push_str(&error.to_string());
        cause = error.source();
    }
    text
}
