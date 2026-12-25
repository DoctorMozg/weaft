//! Private compilation of the Antigravity role qualified in ADR-0029.

pub use super::antigravity_private::Args;
use super::antigravity_private::{self, HOST, Members, ReadReplyTarget, SourcePin};
use super::pipeline::unit_params;
use miette::{bail, miette};
use std::path::Path;
use std::process::ExitCode;
use weaft_core::compile::{CompanionRender, RenderCtx, render_plugin_markdown};
use weaft_core::ir::Project;
use weaft_hosts::capability::{ANTIGRAVITY, HostCapabilities, PackageSpec, PluginCell};
use weaft_hosts::kind::ArtifactKind;

const PLUGIN: &str = "mz-research-pipe";
const ROLE: &str = "pipeline-back-translator";
const ROLE_FILE: &str = "plugins/mz-research-pipe/agents/pipeline-back-translator.md";
const PLUGIN_FILE: &str = "plugins/mz-research-pipe/plugin.yaml";
const POLICY: &str = "shared/review-isolation.md";
const POLICY_FILE: &str = "plugins/mz-research-pipe/shared/review-isolation.md";
const SOURCE: [SourcePin; 3] = [
    (
        PLUGIN_FILE,
        &[
            "410f6cea1db125b84825345ce2f3ab652b05d6a6bfcd49d7903e230f14359319",
            "410f6cea1db125b84825345ce2f3ab652b05d6a6bfcd49d7903e230f14359319",
            "410f6cea1db125b84825345ce2f3ab652b05d6a6bfcd49d7903e230f14359319",
            "c445a53d7a07e0417be6b62886049405534b29fb5028e6510feec108ec64a855",
        ],
    ),
    (
        ROLE_FILE,
        &[
            "ed5a0ff1460983908b1cb3568e441d490b902ea9aba8f632451c195bfa3e5546",
            "8d1a6c8e962d949744ad34861e9b002eca51027512d8a542eee0262aadd76162",
        ],
    ),
    (
        POLICY_FILE,
        &[
            "d683efcf2c263a57181d1d7911256443999f0e01be15f57b4d9016cf86664454",
            "a387a5016717c7719c72e190b4e51f457dc6497639f17d49d0bc9f526bdfdec5",
            "0a4280fc0cb11c911f796536dc8634f25072b77cab7d2e99652e3d5951bdfd09",
        ],
    ),
];
const OUTPUT: [&str; 2] = [
    "b288d3586776cd193f785b19ecf375f8518da094913bf0c758b36fcc477646e5",
    "808ad8afc5f0380645c666f9be8cc06b7ae376e085108c2c3215dc8fca67ca01",
];
const PACKAGE_PATHS: [&str; 3] = [
    ROLE_FILE,
    "plugins/mz-research-pipe/plugin.json",
    POLICY_FILE,
];

static STAGING_HOST: HostCapabilities = {
    let mut host = ANTIGRAVITY;
    host.package = Some(PackageSpec::new(Some("plugin.json"), None, None, false));
    host.kinds.0[ArtifactKind::Subagent.index()].plugin =
        PluginCell::native("agents/{name}.md", false);
    host
};

const STAGING_TARGET: ReadReplyTarget = ReadReplyTarget {
    host: &STAGING_HOST,
    role: ROLE,
};

pub fn run(manifest: &Path, args: &Args) -> miette::Result<ExitCode> {
    let project = antigravity_private::load(manifest, &args.agy)?;
    let members = compile(project, args.t3)?;
    antigravity_private::stage(
        &args.out,
        &members,
        "compiled back-translator package",
        OUTPUT[usize::from(args.t3)],
    )?;
    eprintln!(
        "staged the approved back-translator in {}",
        args.out.display()
    );
    Ok(ExitCode::SUCCESS)
}

fn compile(mut project: Project, t3: bool) -> miette::Result<Members> {
    if project.info.name != "mozg-pipelines" || !project.info.targets.supports(HOST) {
        bail!("expected the approved Mozg Antigravity source project");
    }
    let path = project.root.join(ROLE_FILE);
    let overrides = [("t3".to_owned(), t3.to_string())];

    let policy = render_policy(&project, &overrides)?;
    project.artifacts.clear();
    let collection = project.collection.as_mut().expect("matched plugin unit");
    collection.plugins.retain(|plugin| plugin.name == PLUGIN);
    collection.shared_resources.clear();
    let plugin = &mut collection.plugins[0];
    plugin.root_files = Default::default();
    plugin.artifacts.retain(|artifact| {
        artifact.kind == ArtifactKind::Subagent
            && artifact.source_path == path
            && artifact.frontmatter.name == ROLE
    });
    if plugin.artifacts.len() != 1 {
        bail!("expected one verified source for {PLUGIN}/{ROLE}");
    }

    let mut members = antigravity_private::compile(&project, &STAGING_TARGET, &overrides)?;
    antigravity_private::verify_source(&project, &SOURCE)?;
    members.insert(POLICY_FILE.to_owned(), policy);
    if members.len() != PACKAGE_PATHS.len()
        || PACKAGE_PATHS.iter().any(|key| !members.contains_key(*key))
    {
        bail!("unexpected back-translator package inventory");
    }
    Ok(members)
}

fn render_policy(project: &Project, overrides: &[(String, String)]) -> miette::Result<Vec<u8>> {
    let unit = project
        .units()
        .into_iter()
        .find(|unit| unit.plugin_name() == Some(PLUGIN))
        .ok_or_else(|| miette!("missing the approved {PLUGIN} package"))?;
    let plugin = unit.plugin.expect("matched plugin name");
    let file = plugin
        .root_files
        .files
        .select(HOST)
        .find_map(|(destination, candidate)| {
            (destination == Path::new(POLICY))
                .then_some(candidate)
                .flatten()
        })
        .ok_or_else(|| miette!("missing the approved {POLICY} companion"))?;
    if file.authored != project.root.join(POLICY_FILE) {
        bail!(
            "unexpected Antigravity origin for {POLICY}: {}",
            file.authored.display()
        );
    }
    let params = unit_params(unit, overrides)?;
    let ctx = RenderCtx::for_unit(unit, &STAGING_HOST, &params);
    let CompanionRender::Emitted { bytes, findings } = render_plugin_markdown(file, &ctx)? else {
        bail!("the approved Antigravity policy was omitted");
    };
    if !findings.is_empty() {
        bail!("the approved Antigravity policy has companion findings");
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "antigravity_back_translator_tests.rs"]
mod tests;
