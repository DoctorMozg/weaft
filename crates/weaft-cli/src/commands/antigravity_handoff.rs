//! Package the verified handoff skill and six approved Antigravity hooks.

use super::antigravity_hook_packages::{approved_members, inventory, stage};
use super::archive::file_mode;
use super::build::filesystem_member_path;
use super::pipeline::{CompileInput, compile_target, finish_target};
use super::plugin_filter::PluginFilter;
use miette::{IntoDiagnostic, Result, bail, miette};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Artifact, Project};
use weaft_core::overrides::OverrideView;
use weaft_core::plugin::Marketplace;
use weaft_hosts::capability::{ANTIGRAVITY, HostCapabilities, PackageSpec, PluginCell};
use weaft_hosts::kind::ArtifactKind;
use weaft_targets::antigravity::Antigravity;
use weaft_targets::{EmittedFile, PluginPackage, Target};

const HANDOFF_PLUGIN: &str = "mz-handoff";
const SKILL_SOURCE: &str = "plugins/mz-handoff/skills/handoff/SKILL.md";
const MANIFEST: &str = "plugins/mz-handoff/plugin.json";
const APPROVED_INVENTORY: &str = "f7384a719323b619739f901551b59596aa16f7358890f4b00ac3ecd5ce6a36a2";

static HANDOFF: HostCapabilities = {
    let mut host = ANTIGRAVITY;
    host.package = Some(PackageSpec::new(
        Some("plugin.json"),
        None,
        Some("assets/logo.{ext}"),
        true,
    ));
    host.kinds.0[ArtifactKind::Skill.index()].plugin =
        PluginCell::native("skills/{name}/SKILL.md", false);
    host
};

type Members = BTreeMap<String, Vec<u8>>;

#[derive(clap::Args)]
pub struct Args {
    /// New directory for the verified handoff and hook packages.
    #[arg(long)]
    out: PathBuf,
}

struct HandoffTarget;

impl Target for HandoffTarget {
    fn id(&self) -> &'static str {
        HANDOFF.id
    }

    fn capabilities(&self) -> &'static HostCapabilities {
        &HANDOFF
    }

    fn preflight(&self, artifact: &Artifact, view: &OverrideView) -> Vec<Diagnostic> {
        Antigravity.preflight(artifact, view)
    }

    fn package_files(
        &self,
        host: &HostCapabilities,
        packages: &[PluginPackage<'_>],
        marketplace: Option<&Marketplace>,
    ) -> std::result::Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        Antigravity.package_files(host, packages, marketplace)
    }
}

pub fn run(manifest: &Path, args: &Args) -> Result<ExitCode> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        bail!("this bundle is qualified only on Linux x86-64");
    }
    let project = super::load(manifest)?;
    let handoff = handoff_project(&project)?;
    let hooks = approved_members(&project)?;
    let without_t3 = compile_handoff(&handoff, "false")?;
    let with_t3 = compile_handoff(&handoff, "true")?;
    if without_t3 != with_t3 {
        bail!("Antigravity handoff outputs differ between the two T3 variants");
    }
    let members = join_approved_members(hooks, without_t3)?;
    stage(&args.out, &members)?;
    eprintln!(
        "staged approved Antigravity handoff and hooks in {}",
        args.out.display()
    );
    Ok(ExitCode::SUCCESS)
}

fn handoff_project(project: &Project) -> Result<Project> {
    if project.info.name != "mozg-pipelines" || !project.info.targets.supports(HANDOFF.id) {
        bail!("Antigravity handoff packaging requires the approved Mozg project");
    }
    let mut projection = project.clone();
    projection.artifacts.clear();
    let collection = projection
        .collection
        .as_mut()
        .ok_or_else(|| miette!("Antigravity handoff packaging requires a plugin collection"))?;
    collection
        .plugins
        .retain(|plugin| plugin.name == HANDOFF_PLUGIN);
    let [plugin] = collection.plugins.as_mut_slice() else {
        bail!("expected exactly one approved Antigravity handoff plugin");
    };
    let source_path = project.root.join(SKILL_SOURCE);
    let mut matching = plugin.artifacts.iter().filter(|artifact| {
        artifact.kind == ArtifactKind::Skill && artifact.frontmatter.name == "handoff"
    });
    let skill = matching
        .next()
        .filter(|skill| skill.source_path == source_path)
        .ok_or_else(|| miette!("missing the approved handoff skill at {SKILL_SOURCE}"))?;
    if matching.next().is_some() || !plugin.shadowed_skills.is_empty() {
        bail!("ambiguous handoff skill declarations in {HANDOFF_PLUGIN}");
    }
    plugin.artifacts = vec![skill.clone()];
    Ok(projection)
}

fn compile_handoff(project: &Project, t3: &str) -> Result<Members> {
    let overrides = [("t3".to_owned(), t3.to_owned())];
    let filter = PluginFilter::All;
    let input = CompileInput::new(project, &overrides, true, &filter);
    let compiled = compile_target(&input, &HandoffTarget).map_err(|failure| {
        super::report(&failure.diags);
        super::build::report_param_errors(&failure.param_errors);
        failure.error
    })?;
    let (compiled, diagnostics) = finish_target(compiled, &filter);
    if super::report(&diagnostics).has_errors() {
        bail!("could not compile the approved Antigravity handoff skill with t3={t3}");
    }
    compiled
        .into_iter()
        .map(|(path, member)| {
            if !path.starts_with("plugins/mz-handoff") || member.mode != file_mode(&path) {
                bail!(
                    "unexpected Antigravity handoff member or mode: {}",
                    path.display()
                );
            }
            Ok((filesystem_member_path(&path), member.bytes()?.into_owned()))
        })
        .collect()
}

fn join_approved_members(mut hooks: Members, mut handoff: Members) -> Result<Members> {
    let manifest = handoff
        .remove(MANIFEST)
        .ok_or_else(|| miette!("the Antigravity handoff package manifest was not emitted"))?;
    let mut parsed: serde_json::Value = serde_json::from_slice(&manifest).into_diagnostic()?;
    let logo = parsed
        .as_object_mut()
        .and_then(|fields| fields.remove("logo"));
    let hook_manifest: serde_json::Value = serde_json::from_slice(
        hooks
            .get(MANIFEST)
            .ok_or_else(|| miette!("missing the approved handoff hook manifest"))?,
    )
    .into_diagnostic()?;
    if logo.as_ref().and_then(serde_json::Value::as_str) != Some("assets/logo.png")
        || parsed != hook_manifest
    {
        bail!("the compiled Antigravity handoff manifest differs from the approved package");
    }
    hooks.insert(MANIFEST.to_owned(), manifest);
    for (path, bytes) in handoff {
        if hooks.get(&path).is_some_and(|approved| approved != &bytes) {
            bail!("compiled Antigravity handoff member conflicts with approved hooks: {path}");
        }
        hooks.insert(path, bytes);
    }
    if format!("{:x}", Sha256::digest(inventory(&hooks).as_bytes())) != APPROVED_INVENTORY {
        bail!("Antigravity handoff and hook inventory does not match the approved fingerprint");
    }
    Ok(hooks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &Path, name: &str, contents: &str) {
        let file = root.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }

    #[test]
    fn handoff_projection_keeps_only_the_pinned_skill() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "weaft.yaml",
            "name: mozg-pipelines\nversion: 1.0.0\nplugins_dir: plugins\n",
        );
        write(
            root,
            SKILL_SOURCE,
            "---\nname: handoff\ndescription: A handoff\n---\nBody\n",
        );
        write(
            root,
            "plugins/mz-handoff/skills/extra.md",
            "---\nname: extra\ndescription: Another skill\n---\nBody\n",
        );
        write(
            root,
            "plugins/mz-handoff/agents/extra.md",
            "---\nname: extra\ndescription: Another agent\n---\nBody\n",
        );
        write(root, "plugins/extra/plugin.yaml", "version: 1.0.0\n");
        let project = super::super::load(&root.canonicalize().unwrap()).unwrap();
        let projected = handoff_project(&project).unwrap();
        let units = projected.units();
        assert!(units[0].artifacts().is_empty());
        assert_eq!(units.len(), 2);
        assert_eq!(units[1].plugin_name(), Some(HANDOFF_PLUGIN));
        let [skill] = units[1].artifacts() else {
            panic!("expected just the handoff skill");
        };
        assert_eq!(
            skill.source_path,
            root.canonicalize().unwrap().join(SKILL_SOURCE)
        );
        assert_eq!(skill.kind, ArtifactKind::Skill);
    }

    #[test]
    fn altered_hook_bytes_cannot_join_the_staged_bundle() {
        let hook_manifest = br#"{"name":"mz-handoff"}"#.to_vec();
        let skill_manifest = br#"{"name":"mz-handoff","logo":"assets/logo.png"}"#.to_vec();
        let script = "plugins/mz-handoff/scripts/handoff-session.sh";
        let hooks = Members::from([
            (MANIFEST.to_owned(), hook_manifest),
            (script.to_owned(), b"approved".to_vec()),
        ]);
        let handoff = Members::from([
            (MANIFEST.to_owned(), skill_manifest),
            (script.to_owned(), b"changed".to_vec()),
        ]);
        let error = join_approved_members(hooks, handoff).unwrap_err();
        assert!(error.to_string().contains(script));
    }
}
