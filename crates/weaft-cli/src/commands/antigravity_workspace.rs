//! Private staging of the qualified Antigravity workspace workflow.

pub use super::antigravity_private::Args;
use super::antigravity_private::{self, HOST, Members, ReadReplyTarget, SourcePin};
use miette::{bail, miette};
use std::path::Path;
use std::process::ExitCode;
use weaft_core::ir::{Artifact, Project};
use weaft_hosts::capability::{ANTIGRAVITY, HostCapabilities, PackageSpec, PluginCell};
use weaft_hosts::kind::ArtifactKind;

const PLUGIN: &str = "mz-workspace";
const ROLE: &str = "workspace-evidence-reviewer";
const ROLE_FILE: &str = "plugins/mz-workspace/agents/workspace-evidence-reviewer.md";
const SKILLS: [(&str, &str); 3] = [
    (
        "workspace-init",
        "plugins/mz-workspace/skills/workspace-init/SKILL.md",
    ),
    (
        "workspace-query",
        "plugins/mz-workspace/skills/workspace-query/SKILL.md",
    ),
    (
        "workspace-scan",
        "plugins/mz-workspace/skills/workspace-scan/SKILL.md",
    ),
];
const SOURCES: [SourcePin; 5] = [
    (
        "plugins/mz-workspace/plugin.yaml",
        &[
            "15da8a583b5acc3ed6a5d806c61938ad07fdb6ed48eb232766a45899070932a5",
            "15da8a583b5acc3ed6a5d806c61938ad07fdb6ed48eb232766a45899070932a5",
            "15da8a583b5acc3ed6a5d806c61938ad07fdb6ed48eb232766a45899070932a5",
            "761ea27be3b9851b254a95a6912cf0bb4a7841dd6289f2debb50f3ae1fddc618",
        ],
    ),
    (
        ROLE_FILE,
        &["462fb0d4c55d834ea9f6b72d9b50e01b3a33a7b213067c1b050c8bfa1820389f"],
    ),
    (
        SKILLS[0].1,
        &[
            "3153c41d2f2c7229304cf138465dd8c2ee85811db4e9e6ef51d36cbfb4e4a3c1",
            "d98e25dce2c6680cdf3f74e69efefa634f56ef9bae8533eae91877e3597a15d0",
        ],
    ),
    (
        SKILLS[1].1,
        &[
            "dbc44d71b8069c68aaab57e1cc274eeec3b2ce9a66f7579ecc762eb0578ee9c3",
            "e6df78a35a9788c7b4f0bb5fe3fb1c1d0ffee28a21ae8ffdda2017c6e6da32a5",
        ],
    ),
    (
        SKILLS[2].1,
        &[
            "1f030717af5e749ba08c6235f93514cccb8cf264a2e423174cc83e77721ce9e7",
            "7794829bc410e71c7f260db9b13db651a4b3bc015dae17aac47a3117074b575f",
        ],
    ),
];
const OUTPUT: [&str; 2] = [
    "f74fb33bf342cce0a94b9e3a0e12a430ef19b93bbf2a81253d0ecb95d47b4645",
    "a2709f48bd8602c72993bacc003c15c6a1b0a3d4decc43037aebff8d15f0df6f",
];

static WORKSPACE_HOST: HostCapabilities = {
    let mut host = ANTIGRAVITY;
    host.package = Some(PackageSpec::new(
        Some("plugin.json"),
        None,
        Some("assets/logo.{ext}"),
        true,
    ));
    host.kinds.0[ArtifactKind::Skill.index()].plugin =
        PluginCell::native("skills/{name}/SKILL.md", false);
    host.kinds.0[ArtifactKind::Subagent.index()].plugin =
        PluginCell::native("agents/{name}.md", false);
    host
};

const TARGET: ReadReplyTarget = ReadReplyTarget {
    host: &WORKSPACE_HOST,
    role: ROLE,
};

pub fn run(manifest: &Path, args: &Args) -> miette::Result<ExitCode> {
    let project = antigravity_private::load(manifest, &args.agy)?;
    let members = compile(project, args.t3)?;
    antigravity_private::stage(
        &args.out,
        &members,
        "compiled workspace package",
        OUTPUT[usize::from(args.t3)],
    )?;
    eprintln!(
        "staged the qualified workspace package in {}",
        args.out.display()
    );
    Ok(ExitCode::SUCCESS)
}

fn compile(project: Project, t3: bool) -> miette::Result<Members> {
    let project = project_workspace(project)?;
    let overrides = [("t3".to_owned(), t3.to_string())];
    let members = antigravity_private::compile(&project, &TARGET, &overrides)?;
    antigravity_private::verify_source(&project, &SOURCES)?;
    Ok(members)
}

fn project_workspace(mut project: Project) -> miette::Result<Project> {
    if project.info.name != "mozg-pipelines" || !project.info.targets.supports(HOST) {
        bail!("expected the qualified Mozg Antigravity source project");
    }
    project.artifacts.clear();
    let collection = project
        .collection
        .as_mut()
        .ok_or_else(|| miette!("Antigravity workspace staging requires a plugin collection"))?;
    collection.shared_resources.clear();
    collection.plugins.retain(|plugin| plugin.name == PLUGIN);
    let [plugin] = collection.plugins.as_slice() else {
        bail!("expected exactly one {PLUGIN} package");
    };
    let scope = &plugin.artifacts;
    let matches = |kind, name, relative| {
        scope
            .iter()
            .filter(|artifact| same_origin(artifact, kind, name, &project.root.join(relative)))
            .count()
            == 1
    };
    if scope.len() != SKILLS.len() + 1
        || !plugin.shadowed_skills.is_empty()
        || !matches(ArtifactKind::Subagent, ROLE, ROLE_FILE)
        || !SKILLS
            .iter()
            .all(|(name, file)| matches(ArtifactKind::Skill, name, file))
    {
        bail!("expected exactly the qualified workspace skills and child worker");
    }
    Ok(project)
}

fn same_origin(artifact: &Artifact, kind: ArtifactKind, name: &str, path: &Path) -> bool {
    artifact.kind == kind && artifact.frontmatter.name == name && artifact.source_path == path
}

#[cfg(test)]
#[path = "antigravity_workspace_tests.rs"]
mod tests;
