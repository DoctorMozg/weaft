//! Admitting an artifact into the host's inventory before it renders.

use crate::compile::findings::restriction_finding;
use crate::compile::locations::{placement_warning, skill_asset_copies, validate_zip_layout_name};
use crate::compile::mode::{CompileMode, HostRun};
use crate::compile::output::GateEntry;
use crate::compile::site::ArtifactSite;
use crate::compile::state::Emissions;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::fs;
use weaft_core::pipeline::overrides::OverrideView;
use weaft_hosts::kind::ArtifactKind;

/// Record `site` for the collision gate, plan its skill assets and raise its placement warning.
pub(in crate::compile) fn record_artifact(
    run: &HostRun<'_>,
    site: &ArtifactSite<'_>,
    unit_assets: &mut Option<Vec<fs::Asset>>,
    emissions: &mut Emissions,
    diags: &mut Vec<Diagnostic>,
) -> miette::Result<()> {
    let ArtifactSite {
        unit,
        artifact,
        resolved,
    } = site;
    let host = run.host();
    validate_zip_layout_name(run.mode == CompileMode::Zip, artifact, resolved)?;
    emissions.push_entry(GateEntry {
        plugin: unit.plugin_name().map(str::to_owned),
        kind: artifact.kind,
        name: artifact.frontmatter.name.clone(),
        placement: resolved.placement,
    });
    if host.supports_assets && artifact.kind == ArtifactKind::Skill && resolved.writes_file() {
        let assets = match &*unit_assets {
            Some(assets) => assets,
            None => unit_assets.insert(fs::list_assets_strict(unit.source_dir())?),
        };
        emissions.push_assets(skill_asset_copies(
            resolved,
            artifact,
            assets,
            &unit.project.root,
        ));
    }
    if let Some(diag) = placement_warning(*unit, artifact, host, resolved)? {
        diags.push(diag);
    }
    Ok(())
}

/// Whether the target accepts the artifact; lint and tokens report a restriction and go on.
pub(in crate::compile) fn accept_artifact(
    run: &HostRun<'_>,
    diags: &mut Vec<Diagnostic>,
    site: &ArtifactSite<'_>,
    view: &OverrideView,
) -> Result<bool, WeftError> {
    match run.target.validate_artifact(site.artifact, view) {
        Ok(()) => Ok(true),
        Err(error) if run.mode.collects_render_errors() => {
            diags.push(restriction_finding(
                error,
                site.artifact,
                site.resolved.plugin,
                &site.unit.project.root,
            )?);
            Ok(false)
        },
        Err(error) => Err(error),
    }
}
