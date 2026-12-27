//! Where an artifact's output lands and the source it came from.

use crate::compile::output::AssetCopy;
use crate::paths::{file_mode, filesystem_member_path, normalize_separators};
use miette::{IntoDiagnostic, WrapErr, bail};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_core::fs;
use weaft_core::ir::{Artifact, Unit};
use weaft_core::pipeline::emit::output_path;
use weaft_core::pipeline::resolve::{Placement, Resolved};
use weaft_core::plugin::diags;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::sourcemap::SourceEntry;

pub(super) fn validate_zip_layout_name(
    zip: bool,
    artifact: &Artifact,
    resolved: &Resolved<'_>,
) -> miette::Result<()> {
    let name = &artifact.frontmatter.name;
    // Check the substitution for separators. The inventory checks the composed components.
    if zip
        && resolved.writes_file()
        && resolved.layout.path_template.contains("{name}")
        && name.contains(['/', '\\'])
    {
        bail!(
            "invalid ZIP layout name {name:?} in {}",
            artifact.source_path.display()
        );
    }
    Ok(())
}

pub(super) type PackageFileCandidate<'a> = (
    Cow<'a, Path>,
    Option<&'a fs::CompanionFile>,
    Option<&'a Path>,
);

pub(super) fn package_file_candidates<'a>(
    unit: Unit<'a>,
    host: &'static str,
) -> impl Iterator<Item = PackageFileCandidate<'a>> {
    let local = unit
        .plugin
        .into_iter()
        .flat_map(move |plugin| {
            let files = &plugin.root_files;
            files.files.select(host).chain(
                files
                    .readme
                    .iter()
                    .map(|file| (Path::new("README.md"), Some(file))),
            )
        })
        .map(|(logical, file)| (Cow::Borrowed(logical), file, None));
    let shared = unit.shared_resources().flat_map(move |resource| {
        resource.files.select(host).map(|(logical, file)| {
            let logical = Path::new(weaft_core::shared_resources::DESTINATION).join(logical);
            (Cow::Owned(logical), file, Some(resource.root.as_path()))
        })
    });
    local.chain(shared)
}

pub(crate) fn companion_skill_dir(
    unit: Unit<'_>,
    resolved: &Resolved<'_>,
    name: &str,
) -> Option<PathBuf> {
    unit.info()
        .targets
        .host(resolved.host_id)
        .is_some_and(|host| resolved.ships_companions(host))
        .then(|| skill_asset_dir(resolved, name))
}

pub(super) fn placement_warning(
    unit: Unit<'_>,
    artifact: &Artifact,
    host: &HostCapabilities,
    resolved: &Resolved<'_>,
) -> miette::Result<Option<Diagnostic>> {
    let diag = match resolved.placement {
        Placement::Pending => Some(diags::opencode_pending(artifact, unit.plugin_name())),
        Placement::Inline if artifact.kind == ArtifactKind::Skill => {
            if let Some(plugin) = unit.plugin_name() {
                if !fs::list_assets(unit.source_dir())?
                    .iter()
                    .any(|asset| legacy_asset(unit, asset))
                {
                    None
                } else {
                    Some(diags::inline_assets(artifact, host.id, plugin))
                }
            } else {
                None
            }
        },
        Placement::Project if unit.project.is_collection() && host.package.is_some() => {
            let path = output_path(resolved, &artifact.frontmatter.name);
            Some(diags::outside_package(
                artifact,
                host.id,
                &path,
                unit.plugin_name(),
            ))
        },
        Placement::Project | Placement::Package | Placement::Inline | Placement::Drop => None,
    };
    Ok(diag)
}

pub(super) fn skill_asset_copies<'a>(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    unit_assets: &'a [fs::Asset],
    unit: Unit<'a>,
) -> impl Iterator<Item = AssetCopy> + 'a {
    let plugin = resolved.plugin.map(str::to_owned);
    let skill_dir = skill_asset_dir(resolved, &artifact.frontmatter.name);
    unit_assets
        .iter()
        .filter(move |asset| legacy_asset(unit, asset))
        .map(move |asset| AssetCopy {
            plugin: plugin.clone(),
            source: asset.absolute.clone(),
            dest: skill_dir.join(&asset.relative),
            source_path: filesystem_member_path(
                asset
                    .absolute
                    .strip_prefix(&unit.project.root)
                    .unwrap_or(&asset.absolute),
            ),
            mode: file_mode(&asset.relative),
        })
}

fn legacy_asset(unit: Unit<'_>, asset: &fs::Asset) -> bool {
    !unit
        .plugin
        .is_some_and(|plugin| plugin.root_files.declares_source(&asset.absolute))
}

/// The directory a skill's bundled assets land in, relative to `dist/<host>/`: the parent of its
/// emitted `SKILL.md` path from [`output_path`].
pub(crate) fn skill_asset_dir(resolved: &Resolved<'_>, name: &str) -> PathBuf {
    Path::new(&normalize_separators(&output_path(resolved, name)))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Resolve parser paths against the manifest directory, including synthetic singleton paths.
pub(super) fn source_entry(
    artifact: &Artifact,
    project_root: &Path,
) -> miette::Result<SourceEntry> {
    let name = &artifact.frontmatter.name;
    let sentinel = format!("<manifest:{name}>");
    let relative = if artifact.source_path == Path::new(&sentinel) {
        Path::new("weaft.yaml")
    } else {
        artifact
            .source_path
            .strip_prefix(project_root)
            .into_diagnostic()
            .wrap_err_with(|| {
                format!(
                    "making source path {} relative to {}",
                    artifact.source_path.display(),
                    project_root.display(),
                )
            })?
    };
    Ok(SourceEntry {
        artifact: name.clone(),
        kind: artifact.kind.serde_name().to_owned(),
        source_path: filesystem_member_path(relative),
    })
}
