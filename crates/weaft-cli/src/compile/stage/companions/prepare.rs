//! Discovering a skill's companions and what that discovery reports.

use super::context::{CompanionPreparation, PreparedCompanions};
use crate::compile::findings::{companion_discovery_error, companion_warning};
use crate::compile::locations::companion_skill_dir;
use crate::compile::mode::CompileMode;
use crate::compile::site::ArtifactSite;
use crate::compile::state::Emissions;
use crate::paths::filesystem_member_path;
use weaft_core::companions::{self, SourceDiscovery};
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::render::RenderCtx;

/// A discovery's result with the findings it raised, to be applied right away to keep their order.
pub(super) struct Prepared {
    companions: Option<PreparedCompanions>,
    findings: Vec<Diagnostic>,
    incomplete_root: Option<String>,
}

impl Prepared {
    fn none() -> Self {
        Self {
            companions: None,
            findings: Vec::new(),
            incomplete_root: None,
        }
    }

    /// A lint discovery failure: reported, with the skill's directory marked incomplete.
    fn failed(finding: Diagnostic, incomplete_root: Option<String>) -> Self {
        Self {
            companions: None,
            findings: vec![finding],
            incomplete_root,
        }
    }

    /// The findings alone, for a check that plans nothing and so marks no directory incomplete.
    pub(super) fn into_findings(self) -> Vec<Diagnostic> {
        self.findings
    }

    pub(super) fn apply(
        self,
        diags: &mut Vec<Diagnostic>,
        emissions: &mut Emissions,
    ) -> Option<PreparedCompanions> {
        diags.extend(self.findings);
        if let Some(root) = self.incomplete_root {
            emissions.mark_companion_root_incomplete(root);
        }
        self.companions
    }
}

/// `selection_failed` is whether any unit's parameters failed; it only matters outside `Reserve`.
pub(super) fn prepare_companions(
    mode: CompileMode,
    site: &ArtifactSite<'_>,
    sources: &SourceDiscovery,
    preparation: CompanionPreparation,
    selection_failed: bool,
) -> Result<Prepared, WeftError> {
    let ArtifactSite {
        unit,
        artifact: owner,
        resolved,
    } = site;
    let Some(root) = companions::directory_root(*unit, owner) else {
        return Ok(Prepared::none());
    };
    let skill_dir = (preparation != CompanionPreparation::Validate)
        .then(|| companion_skill_dir(*unit, resolved, &owner.frontmatter.name))
        .flatten();
    if preparation == CompanionPreparation::Reserve && skill_dir.is_none() {
        return Ok(Prepared::none());
    }
    let discovery = sources.companions(owner, *unit, preparation != CompanionPreparation::Reserve);
    let discovered = match discovery {
        Ok(discovered) => discovered,
        Err(error) if mode == CompileMode::Lint => {
            let finding = companion_discovery_error(&error, owner, &unit.project.root, resolved);
            let incomplete_root = skill_dir
                .filter(|_| preparation == CompanionPreparation::Render)
                .map(|directory| filesystem_member_path(&directory));
            return Ok(Prepared::failed(finding, incomplete_root));
        },
        Err(_) if mode == CompileMode::Tokens && preparation != CompanionPreparation::Render => {
            return Ok(Prepared::none());
        },
        Err(error) => return Err(error),
    };
    let variants = discovered.variants;
    let mut findings = Vec::new();
    // Tokens evaluates preparation at the owning skill, even if another unit failed selection.
    if mode != CompileMode::Tokens
        && preparation != CompanionPreparation::Reserve
        && !selection_failed
    {
        findings.extend(variants.diagnostics(*unit, root, Some(resolved.host_id)));
    }
    if preparation == CompanionPreparation::Render {
        findings.extend(discovered.findings.into_iter().map(|finding| {
            companion_warning(
                finding,
                &owner.frontmatter.name,
                resolved.host_id,
                resolved.plugin,
            )
        }));
    }
    Ok(Prepared {
        companions: Some(PreparedCompanions {
            skill_dir,
            variants,
        }),
        findings,
        incomplete_root: None,
    })
}

/// Report what copying a companion found, and count the copies that weren't skipped.
pub(super) fn take_copied_companions(
    diags: &mut Vec<Diagnostic>,
    site: &ArtifactSite<'_>,
    ctx: &RenderCtx<'_>,
) -> usize {
    let copied = ctx.take_copied_companions(site.artifact);
    let count = copied.len();
    for finding in copied.into_iter().flatten() {
        diags.push(companion_warning(
            finding,
            &site.artifact.frontmatter.name,
            site.resolved.host_id,
            site.resolved.plugin,
        ));
    }
    count
}
