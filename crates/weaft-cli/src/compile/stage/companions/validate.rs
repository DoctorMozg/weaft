//! Checking the companions of skills this compile doesn't render.

use super::context::CompanionPreparation;
use super::prepare::prepare_companions;
use crate::compile::findings::companion_discovery_error;
use crate::compile::mode::CompileMode;
use crate::compile::site::ArtifactSite;
use weaft_core::companions::{self, SourceDiscovery};
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::pipeline::resolve::Placement;

/// Check a skill's companion names without planning them.
pub(in crate::compile) fn validate_companions(
    mode: CompileMode,
    sources: &SourceDiscovery,
    site: &ArtifactSite<'_>,
    selection_failed: bool,
    diags: &mut Vec<Diagnostic>,
) -> Result<(), WeftError> {
    let preparation = CompanionPreparation::Validate;
    let prepared = prepare_companions(mode, site, sources, preparation, selection_failed)?;
    diags.extend(prepared.into_findings());
    Ok(())
}

/// Check the companions of an artifact that never rendered, reporting a failure as a finding.
pub(in crate::compile) fn validate_rejected_companions(
    mode: CompileMode,
    sources: &SourceDiscovery,
    site: &ArtifactSite<'_>,
    selection_failed: bool,
    diags: &mut Vec<Diagnostic>,
) {
    let (unit, owner, resolved) = (site.unit, site.artifact, &site.resolved);
    if mode == CompileMode::Tokens {
        if resolved.placement == Placement::Package {
            if let Some(root) = companions::directory_root(unit, owner) {
                let probe = sources.token_companion_probe(owner, unit);
                let variants = probe.discovery.variants;
                diags.extend(variants.diagnostics(unit, root, Some(resolved.host_id)));
            }
        }
        return;
    }
    // The host-wide scan owns discovery diagnostics after parameter failure.
    if selection_failed {
        return;
    }
    if let Err(error) = validate_companions(mode, sources, site, selection_failed, diags) {
        diags.push(companion_discovery_error(
            &error,
            owner,
            &unit.project.root,
            resolved,
        ));
    }
}
