//! Stage the exact Antigravity hook packages approved in ADR-0042.

use super::archive::{file_mode, validate_component};
use miette::{IntoDiagnostic, WrapErr, bail, miette};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use weaft_core::hooks::HookDocument;
use weaft_core::ir::Project;
use weaft_core::plugin::{Plugin, package_root};
use weaft_hosts::capability::{ANTIGRAVITY, PackageSpec};
use weaft_hosts::hooks::ANTIGRAVITY_HOOKS;
use weaft_hosts::kind::ArtifactKind;
use weaft_targets::antigravity::Antigravity;
use weaft_targets::hooks::{HookContext, translate_candidate};
use weaft_targets::portable_hooks::COMMAND_ADAPTER;
use weaft_targets::{PluginPackage, Target};

const APPROVAL: &str = include_str!("antigravity-hook-approval.json");
const HOST: &str = ANTIGRAVITY.id;
const HOOK_PATH: &str = "hooks.json";

#[derive(clap::Args)]
pub struct Args {
    /// New directory for the hook-only packages. Existing directories are refused.
    #[arg(long)]
    out: PathBuf,
}

#[derive(Deserialize)]
struct Approval {
    adapter_sha256: String,
    packages: BTreeMap<String, PackageApproval>,
}

#[derive(Deserialize)]
struct PackageApproval {
    #[serde(rename = "hook_source_sha256")]
    hook_source: String,
    #[serde(rename = "emitted_hooks_sha256")]
    emitted_hooks: String,
    #[serde(rename = "replay_files_sha256")]
    replay_files: String,
}

type Members = BTreeMap<String, Vec<u8>>;

pub fn run(manifest: &Path, args: &Args) -> miette::Result<ExitCode> {
    let project = super::load(manifest)?;
    let members = approved_members(&project)?;
    stage(&args.out, &members)?;
    let count = members
        .keys()
        .filter(|path| path.ends_with("/plugin.json"))
        .count();
    eprintln!(
        "staged {count} approved Antigravity hook packages in {}",
        args.out.display()
    );
    Ok(ExitCode::SUCCESS)
}

pub(super) fn approved_members(project: &Project) -> miette::Result<Members> {
    let approval: Approval = serde_json::from_str(APPROVAL).into_diagnostic()?;
    if approval.packages.is_empty() {
        bail!("the Antigravity hook approval has no packages");
    }
    collect_packages(project, &approval)
}

fn collect_packages(project: &Project, approval: &Approval) -> miette::Result<Members> {
    let collection = project
        .collection
        .as_ref()
        .ok_or_else(|| miette!("Antigravity hook packaging requires a plugin collection"))?;
    if !project.info.targets.supports(HOST) {
        bail!("the project does not support {HOST}");
    }
    check_digest(
        "Antigravity command adapter",
        COMMAND_ADAPTER,
        &approval.adapter_sha256,
    )?;
    let mut host = ANTIGRAVITY;
    host.package = Some(PackageSpec::new(Some("plugin.json"), None, None, true));

    let mut members = BTreeMap::new();
    let mut packages = Vec::new();
    for (name, approved) in &approval.packages {
        let plugin = collection
            .plugins
            .iter()
            .find(|plugin| plugin.name == *name)
            .ok_or_else(|| miette!("missing approved Antigravity hook package {name}"))?;
        let approved_files = collect_plugin(plugin, approved)
            .wrap_err_with(|| format!("checking Antigravity hook approval for {name}"))?;
        let root = package_root(name);
        members.extend(approved_files.into_iter().map(|(path, bytes)| {
            (
                super::build::filesystem_member_path(&root.join(path)),
                bytes,
            )
        }));
        packages.push(PluginPackage {
            name,
            manifest: &plugin.manifest,
            files: vec![root.join(HOOK_PATH)],
            icon_path: None,
            inline: Vec::new(),
        });
    }
    let manifests = Antigravity
        .package_files(&host, &packages, None)
        .map_err(|diags| {
            miette!(
                "cannot build Antigravity hook manifests\n{}",
                diags
                    .iter()
                    .map(super::render_line)
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        })?;
    for manifest in manifests {
        members.insert(
            super::build::filesystem_member_path(&manifest.relative_path),
            manifest.contents,
        );
    }
    Ok(members)
}

fn approved_hooks(plugin: &Plugin, approval: &PackageApproval) -> miette::Result<Vec<u8>> {
    let hooks: Vec<_> = plugin
        .artifacts
        .iter()
        .filter(|item| item.kind == ArtifactKind::Hook)
        .collect();
    let [hook] = hooks.as_slice() else {
        bail!("expected exactly one approved hook source");
    };
    let path = &hook.source_path;
    let source = std::fs::read(path).into_diagnostic()?;
    check_digest("authored hook source", &source, &approval.hook_source)?;
    let text = std::str::from_utf8(&source).into_diagnostic()?;
    let (doc, _) = HookDocument::parse(path, text).into_diagnostic()?;
    let context = HookContext {
        host: HOST,
        plugin: Some(&plugin.name),
        source_path: path,
    };
    // The source is pinned. The replay output and all staged script bytes are checked below.
    let translated = translate_candidate(&doc, &ANTIGRAVITY_HOOKS, &context)
        .map_err(|errors| miette!("hook translation failed: {errors:?}"))?;
    let generated = translated
        .output
        .ok_or_else(|| miette!("no approved hooks were translated"))?;
    let hooks = generated.to_json().into_bytes();
    check_digest("generated hooks.json", &hooks, &approval.emitted_hooks)?;
    Ok(hooks)
}

fn collect_plugin(plugin: &Plugin, approval: &PackageApproval) -> miette::Result<Members> {
    if !plugin.info.targets.supports(HOST) {
        bail!("the plugin does not support {HOST}");
    }
    if !plugin.root_files.files.errors.is_empty() {
        bail!("the plugin has invalid support-file variants");
    }
    let mut members = BTreeMap::from([
        (HOOK_PATH.to_owned(), approved_hooks(plugin, approval)?),
        (
            "scripts/weaft-adapter.py".to_owned(),
            COMMAND_ADAPTER.to_vec(),
        ),
    ]);
    for (path, file) in plugin.root_files.files.select(HOST) {
        if !path.starts_with("scripts") {
            continue;
        }
        let name = path
            .iter()
            .map(validate_component)
            .collect::<Result<Vec<_>, _>>()?
            .join("/");
        let file = file.ok_or_else(|| miette!("missing Antigravity fallback for {name}"))?;
        if members.insert(name.clone(), file.read_bytes()?).is_some() {
            bail!("the approved runtime reserves {name}");
        }
    }
    check_digest(
        "installed hooks and script inventory",
        inventory(&members).as_bytes(),
        &approval.replay_files,
    )?;
    Ok(members)
}

pub(super) fn inventory(members: &Members) -> String {
    let mut inventory = String::new();
    for (path, bytes) in members {
        writeln!(
            inventory,
            "{:o} {:x} {path}",
            file_mode(Path::new(path)),
            Sha256::digest(bytes)
        )
        .expect("writing to a String cannot fail");
    }
    inventory
}

pub(super) fn check_digest(subject: &str, bytes: &[u8], expected: &str) -> miette::Result<()> {
    let digest = format!("{:x}", Sha256::digest(bytes));
    if digest != expected {
        bail!("{subject} does not match the approved fingerprint");
    }
    Ok(())
}

pub(super) fn stage(out: &Path, members: &Members) -> miette::Result<()> {
    stage_bundle(out, members, &std::fs::DirBuilder::new())
}

pub(super) fn stage_bundle(
    out: &Path,
    members: &Members,
    directory: &std::fs::DirBuilder,
) -> miette::Result<()> {
    match std::fs::symlink_metadata(out) {
        Ok(_) => bail!("output already exists: {}", out.display()),
        Err(error) if error.kind() == ErrorKind::NotFound => {},
        Err(error) => return Err(error).into_diagnostic(),
    }
    let parent = out
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).into_diagnostic()?;
    let staging = tempfile::Builder::new()
        .prefix(".weaft-antigravity-")
        .tempdir_in(parent)
        .into_diagnostic()?;
    for (path, bytes) in members {
        let path = Path::new(path);
        super::write_member(staging.path(), path, bytes, file_mode(path))?;
    }
    directory
        .create(out)
        .into_diagnostic()
        .wrap_err_with(|| format!("reserving new output directory {}", out.display()))?;
    if let Err(error) = std::fs::rename(staging.path().join("plugins"), out.join("plugins")) {
        let failure = Err(error)
            .into_diagnostic()
            .wrap_err_with(|| format!("staging approved packages at {}", out.display()));
        return match std::fs::remove_dir(out) {
            Ok(()) => failure,
            Err(cleanup) => failure.wrap_err(format!(
                "could not remove the output directory {}: {cleanup}",
                out.display()
            )),
        };
    }
    Ok(())
}

#[cfg(test)]
#[path = "antigravity_hook_packages_tests.rs"]
mod tests;
