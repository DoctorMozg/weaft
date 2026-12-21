//! Private compilation of the Antigravity role qualified in ADR-0029.

use super::antigravity_hook_packages::{check_digest, inventory, stage_bundle};
use super::pipeline::{CompileInput, compile_target, finish_target, unit_params};
use super::plugin_filter::PluginFilter;
use miette::{IntoDiagnostic, bail, miette};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use weaft_core::compile::{CompanionRender, RenderCtx, render_plugin_markdown};
use weaft_core::diag::{Diagnostic, FieldPath};
use weaft_core::ir::{Artifact, Project};
use weaft_core::overrides::OverrideView;
use weaft_core::pipeline::map::{FieldTransformSet, MappedFields};
use weaft_core::pipeline::resolve::Resolved;
use weaft_hosts::capability::{ANTIGRAVITY, HostCapabilities, PackageSpec, PluginCell};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC018;
use weaft_targets::antigravity::Antigravity;
use weaft_targets::{EmittedFile, PluginPackage, Target};

const HOST: &str = ANTIGRAVITY.id;
const PLUGIN: &str = "mz-research-pipe";
const ROLE: &str = "pipeline-back-translator";
const ROLE_FILE: &str = "plugins/mz-research-pipe/agents/pipeline-back-translator.md";
const PLUGIN_FILE: &str = "plugins/mz-research-pipe/plugin.yaml";
const POLICY: &str = "shared/review-isolation.md";
const POLICY_FILE: &str = "plugins/mz-research-pipe/shared/review-isolation.md";
const RUNTIME: &str = "93a2c733b736b700109b4efe9455e553fd97727d69f3dd3974cda0229b899a57";
const SOURCE: [(&str, &str); 4] = [
    (
        "weaft.yaml",
        "e84e22d6ef752b8948b44a5814fdc16aaa41bdb085995a48e85f99d40e483433",
    ),
    (
        PLUGIN_FILE,
        "410f6cea1db125b84825345ce2f3ab652b05d6a6bfcd49d7903e230f14359319",
    ),
    (
        ROLE_FILE,
        "ed5a0ff1460983908b1cb3568e441d490b902ea9aba8f632451c195bfa3e5546",
    ),
    (
        POLICY_FILE,
        "d683efcf2c263a57181d1d7911256443999f0e01be15f57b4d9016cf86664454",
    ),
];
const OUTPUT: [&str; 2] = [
    "88796e2b61e76a5ad7baa69034e32ff85c8bb9e7af9038faef561ac035cb29a1",
    "9e9a38a9e4024c79352ba694b780468c3f0794fed5832d951c5f6df6b9d31893",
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

#[derive(clap::Args)]
pub struct Args {
    /// Exact Linux x86-64 Antigravity CLI 1.6.1 executable tested for this role.
    #[arg(long)]
    agy: PathBuf,
    /// New, private staging directory. This command does not install packages.
    #[arg(long)]
    out: PathBuf,
    /// Render the approved T3 Code variant.
    #[arg(long)]
    t3: bool,
}

pub fn run(manifest: &Path, args: &Args) -> miette::Result<ExitCode> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        bail!("this role is qualified only on Linux x86-64");
    }
    if !std::fs::metadata(&args.agy).into_diagnostic()?.is_file() {
        bail!(
            "Antigravity executable is not a regular file: {}",
            args.agy.display()
        );
    }
    let mut agy = std::fs::File::open(&args.agy).into_diagnostic()?;
    let mut digest = Sha256::new();
    std::io::copy(&mut agy, &mut digest).into_diagnostic()?;
    if format!("{:x}", digest.finalize()) != RUNTIME {
        bail!("Antigravity executable does not match the qualified 1.6.1 runtime");
    }

    let manifest = if manifest.is_dir() {
        manifest.join("weaft.yaml")
    } else {
        manifest.to_owned()
    };
    if manifest.file_name() != Some(std::ffi::OsStr::new("weaft.yaml"))
        || !manifest.symlink_metadata().into_diagnostic()?.is_file()
    {
        bail!("expected the approved regular weaft.yaml manifest");
    }
    let project = super::load(&manifest.canonicalize().into_diagnostic()?)?;
    let members = compile(project, args.t3)?;
    let bytes = inventory(&members);
    check_digest(
        "compiled back-translator package",
        bytes.as_bytes(),
        OUTPUT[usize::from(args.t3)],
    )
    .map_err(|error| {
        error.wrap_err(format!(
            "inventory digest {:x}",
            Sha256::digest(bytes.as_bytes())
        ))
    })?;

    let directory = std::fs::DirBuilder::new();
    #[cfg(unix)]
    let directory = {
        use std::os::unix::fs::DirBuilderExt;
        let mut directory = directory;
        directory.mode(0o700);
        directory
    };
    stage_bundle(&args.out, &members, &directory)?;
    eprintln!(
        "staged the approved back-translator in {}",
        args.out.display()
    );
    Ok(ExitCode::SUCCESS)
}

fn compile(mut project: Project, t3: bool) -> miette::Result<BTreeMap<String, Vec<u8>>> {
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

    let input = CompileInput::new(&project, &overrides, true, &PluginFilter::All);
    let target = StagingTarget;
    let output = compile_target(&input, &target).map_err(|failure| {
        super::report(&failure.diags);
        failure.error
    })?;
    let (files, diagnostics) = finish_target(output, &PluginFilter::All);
    if super::report(&diagnostics).has_errors() {
        bail!("Antigravity staging failed validation");
    }
    for (relative, expected) in SOURCE {
        let source = project.root.join(relative);
        if source.canonicalize().into_diagnostic()? != source {
            bail!("unexpected origin for approved source {}", source.display());
        }
        check_digest(
            relative,
            &std::fs::read(source).into_diagnostic()?,
            expected,
        )?;
    }
    let mut members = BTreeMap::new();
    for (path, file) in files {
        let key = super::build::filesystem_member_path(&path);
        if file.mode != super::archive::file_mode(&path) {
            bail!("unexpected mode for {key}");
        }
        members.insert(key, file.contents);
    }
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

struct StagingTarget;

impl Target for StagingTarget {
    fn id(&self) -> &'static str {
        HOST
    }

    fn capabilities(&self) -> &'static HostCapabilities {
        &STAGING_HOST
    }

    fn preflight(&self, artifact: &Artifact, view: &OverrideView) -> Vec<Diagnostic> {
        let mut findings = Vec::new();
        let mut reject = |path: FieldPath| {
            findings.push(
                Diagnostic::error(
                    &WLC018,
                    format!("`{path}` differs from the approved back-translator profile"),
                )
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_host(HOST)
                .guarding(path),
            );
        };
        let fields = &artifact.frontmatter.fields;
        if fields.get("tools") != Some(&vec!["Read", "SendMessage"].into()) {
            reject(FieldPath::top_level("tools"));
        }
        if fields.get("main_agent") != Some(&false.into()) {
            reject(FieldPath::top_level("main_agent"));
        }
        if fields.contains_key("readonly") {
            reject(FieldPath::top_level("readonly"));
        }
        let expected = [
            ("model", "inherit".into()),
            ("tools", vec!["read_file", "send_message"].into()),
            ("command_execution_policy", "off".into()),
            ("inherit_customizations", false.into()),
            ("inherit_mcp", false.into()),
        ];
        for (key, value) in &expected {
            if view.get(key) != Some(value) {
                reject(view.leaf(key).map_or_else(
                    || FieldPath::override_leaf(HOST, None, key),
                    weaft_core::overrides::AuthoredLeaf::field_path,
                ));
            }
        }
        for leaf in view.leaves() {
            if leaf.param.is_some() || !expected.iter().any(|(key, _)| *key == leaf.key) {
                reject(leaf.field_path());
            }
        }
        findings
    }

    fn field_transforms(&self) -> &'static dyn FieldTransformSet {
        Antigravity.field_transforms()
    }

    fn frame_artifact(
        &self,
        resolved: &Resolved<'_>,
        mut fields: MappedFields,
        body: &str,
    ) -> String {
        fields.extend([
            ("tools".into(), vec!["read_file", "send_message"].into()),
            ("commandExecutionPolicy".into(), "off".into()),
            ("inheritCustomizations".into(), false.into()),
            ("inheritMcp".into(), false.into()),
        ]);
        Antigravity.frame_artifact(resolved, fields, body)
    }

    fn package_files(
        &self,
        host: &HostCapabilities,
        packages: &[PluginPackage<'_>],
        marketplace: Option<&weaft_core::plugin::Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        Antigravity.package_files(host, packages, marketplace)
    }
}

#[cfg(test)]
mod tests;
