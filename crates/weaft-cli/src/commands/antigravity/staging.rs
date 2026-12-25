//! Shared compiler checks for private, pinned Antigravity staging commands.

use super::hooks::{check_digest, inventory, stage_bundle};
use crate::compile::driver::compile_target;
use crate::compile::finish::finish_target;
use crate::compile::input::CompileInput;
use crate::compile::load as load_project;
use crate::compile::plugin_filter::PluginFilter;
use crate::diagnostics::report;
use crate::paths::{file_mode, filesystem_member_path};
use miette::{IntoDiagnostic, bail};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weaft_core::diag::{Diagnostic, FieldPath};
use weaft_core::ir::{Artifact, Project};
use weaft_core::pipeline::map::{FieldTransformSet, MappedFields};
use weaft_core::pipeline::overrides::OverrideView;
use weaft_core::pipeline::resolve::Resolved;
use weaft_hosts::capability::{ANTIGRAVITY, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC018;
use weaft_targets::antigravity::Antigravity;
use weaft_targets::{EmittedFile, PluginPackage, Target};

pub(super) const HOST: &str = ANTIGRAVITY.id;
const RUNTIME: &str = "93a2c733b736b700109b4efe9455e553fd97727d69f3dd3974cda0229b899a57";
const MANIFESTS: [&str; 4] = [
    "e84e22d6ef752b8948b44a5814fdc16aaa41bdb085995a48e85f99d40e483433",
    "c9d15caedca4e95da32181571a3f6d04842e5306638aa4b0f254e171513edb40",
    "73a0d9121cce1b5ee8da87ea4ebb46b428ebfcad27eeadccb50e6ceaaf446913",
    "6060a66bb3331b75dc715bb414292900c27bff5c967257ce3f0286c2164d124a",
];
pub(super) type Members = BTreeMap<String, Vec<u8>>;
// Digests follow manifest order. The last digest carries forward if the source is unchanged.
pub(super) type SourcePin = (&'static str, &'static [&'static str]);

#[derive(clap::Args)]
pub struct Args {
    /// Exact Linux x86-64 Antigravity CLI 1.6.1 executable tested for this role.
    #[arg(long)]
    pub(super) agy: PathBuf,
    /// New, private staging directory. This command does not install packages.
    #[arg(long)]
    pub(super) out: PathBuf,
    /// Render the approved T3 Code variant.
    #[arg(long)]
    pub(super) t3: bool,
}

pub(super) fn load(manifest: &Path, agy: &Path) -> miette::Result<Project> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        bail!("this role is qualified only on Linux x86-64");
    }
    if !std::fs::metadata(agy).into_diagnostic()?.is_file() {
        bail!(
            "Antigravity executable is not a regular file: {}",
            agy.display()
        );
    }
    let mut agy = std::fs::File::open(agy).into_diagnostic()?;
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
    load_project(&manifest.canonicalize().into_diagnostic()?)
}

pub(super) fn stage(
    output: &Path,
    members: &Members,
    subject: &str,
    expected: &str,
) -> miette::Result<()> {
    let bytes = inventory(members);
    check_digest(subject, bytes.as_bytes(), expected).map_err(|error| {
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
    stage_bundle(output, members, &directory)
}

pub(super) fn verify_source(project: &Project, sources: &[SourcePin]) -> miette::Result<()> {
    let manifest = format!("{:x}", Sha256::digest(read_source(project, "weaft.yaml")?));
    let revision = MANIFESTS
        .iter()
        .position(|expected| *expected == manifest)
        .ok_or_else(|| miette::miette!("weaft.yaml does not match the approved fingerprint"))?;
    for &(relative, digests) in sources {
        let expected = digests[revision.min(digests.len() - 1)];
        check_digest(relative, &read_source(project, relative)?, expected)?;
    }
    Ok(())
}

fn read_source(project: &Project, relative: &str) -> miette::Result<Vec<u8>> {
    let source = project.root.join(relative);
    if source.canonicalize().into_diagnostic()? != source {
        bail!("unexpected origin for approved source {}", source.display());
    }
    std::fs::read(source).into_diagnostic()
}

pub(super) fn compile(
    project: &Project,
    target: &dyn Target,
    overrides: &[(String, String)],
) -> miette::Result<Members> {
    let input = CompileInput::new(project, overrides, true, &PluginFilter::All);
    let output = compile_target(&input, target).map_err(|failure| {
        report(&failure.diags);
        failure.error
    })?;
    let (files, diagnostics) = finish_target(output, &PluginFilter::All);
    if report(&diagnostics).has_errors() {
        bail!("Antigravity staging failed validation");
    }
    let mut members = BTreeMap::new();
    for (path, file) in files {
        let key = filesystem_member_path(&path);
        if file.mode != file_mode(&path) {
            bail!("unexpected mode for {key}");
        }
        members.insert(key, file.bytes()?.into_owned());
    }
    Ok(members)
}

pub(super) struct ReadReplyTarget {
    pub host: &'static HostCapabilities,
    pub role: &'static str,
}

impl Target for ReadReplyTarget {
    fn id(&self) -> &'static str {
        HOST
    }

    fn capabilities(&self) -> &'static HostCapabilities {
        self.host
    }

    fn preflight(&self, artifact: &Artifact, view: &OverrideView) -> Vec<Diagnostic> {
        if artifact.kind != ArtifactKind::Subagent {
            return Antigravity.preflight(artifact, view);
        }
        let mut findings = Vec::new();
        let mut reject = |path: FieldPath| {
            findings.push(
                Diagnostic::error(
                    &WLC018,
                    format!("`{path}` differs from the approved {} profile", self.role),
                )
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_host(HOST)
                .guarding(path),
            );
        };
        if artifact.frontmatter.name != self.role {
            reject(FieldPath::top_level("name"));
        }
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
                    weaft_core::pipeline::overrides::AuthoredLeaf::field_path,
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
        if resolved.effective_kind != ArtifactKind::Subagent {
            return Antigravity.frame_artifact(resolved, fields, body);
        }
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
        marketplace: Option<&weaft_core::ir::Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        Antigravity.package_files(host, packages, marketplace)
    }
}
