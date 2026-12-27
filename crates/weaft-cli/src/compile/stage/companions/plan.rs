//! Planning the files a skill's companions become.

use super::context::{CompanionCx, CompanionPreparation, PreparedCompanions};
use super::outcome::{RenderedAt, RenderedCompanion, handle_companion_render};
use super::prepare::prepare_companions;
use crate::compile::findings::{companion_warning, required_companion_error};
use crate::compile::locations::source_entry;
use crate::compile::mode::CompileMode;
use crate::compile::output::{Companion, Unrendered};
use crate::compile::site::{ArtifactSite, CompanionPlan, UnitRender};
use crate::compile::state::Emissions;
use crate::output::archive::inventory::FileOrigin;
use crate::paths::{file_mode, filesystem_member_path};
use std::path::{Path, PathBuf};
use weaft_core::companions::{CompanionCandidate, SourceDiscovery};
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::emit::output_path;
use weaft_core::pipeline::resolve::Placement;
use weaft_core::plugin::diags;
use weaft_core::render;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;
use weaft_hosts::sourcemap::SourceEntry;

/// One companion file to plan: what it was found as, its logical name and where it lands.
struct CompanionSlot<'a> {
    candidate: &'a CompanionCandidate,
    logical: &'a Path,
    path: PathBuf,
}

impl CompanionSlot<'_> {
    /// The planned file; without `bytes` it only holds the path.
    fn companion(self, site: &ArtifactSite<'_>, bytes: Option<Vec<u8>>) -> Companion {
        Companion {
            plugin: site.resolved.plugin.map(str::to_owned),
            source: SourceEntry {
                artifact: site.artifact.frontmatter.name.clone(),
                kind: "companion".to_owned(),
                source_path: filesystem_member_path(&self.candidate.source_path),
            },
            bytes,
            stream_source: None,
            mode: file_mode(self.logical),
            path: self.path,
            budget: site.resolved.cell.budget,
            icon: false,
            origin: FileOrigin::Local,
            reserved: false,
        }
    }
}

/// Reserve the path of an artifact an excluded plugin would have written, and its companions.
pub(in crate::compile) fn reserve_artifact(
    mode: CompileMode,
    sources: &SourceDiscovery,
    site: &ArtifactSite<'_>,
    emissions: &mut Emissions,
    diags: &mut Vec<Diagnostic>,
) -> miette::Result<()> {
    let (artifact, resolved) = (site.artifact, &site.resolved);
    emissions.push_unrendered(Unrendered {
        plugin: resolved.plugin.map(str::to_owned),
        path: output_path(resolved, &artifact.frontmatter.name),
        source: Some(source_entry(artifact, &site.unit.project.root)?),
    });
    let preparation = CompanionPreparation::Reserve;
    let prepared = prepare_companions(mode, site, sources, preparation, false)?;
    let Some(PreparedCompanions {
        skill_dir: Some(skill_dir),
        variants,
    }) = prepared.apply(diags, emissions)
    else {
        return Ok(());
    };
    for (logical, candidate) in variants.select(resolved.host_id) {
        if let Some(candidate) = candidate {
            let slot = CompanionSlot {
                candidate,
                logical,
                path: skill_dir.join(logical),
            };
            emissions.push_companion(Companion {
                reserved: true,
                ..slot.companion(site, None)
            });
        }
    }
    Ok(())
}

impl CompanionCx<'_, '_> {
    pub(super) fn plan_companions(
        &mut self,
        site: &ArtifactSite<'_>,
        plan: CompanionPlan<'_, '_>,
        copied: usize,
        prepared: &PreparedCompanions,
    ) -> miette::Result<bool> {
        let host = site.resolved.host_id;
        let name = &site.artifact.frontmatter.name;
        let plugin = site.resolved.plugin;
        let Some(skill_dir) = &prepared.skill_dir else {
            let count = prepared
                .variants
                .select(host)
                .filter(|(_, source)| source.is_some())
                .count()
                .saturating_sub(copied);
            if count > 0 && matches!(plan, CompanionPlan::Select(_)) {
                self.built.diags.push(
                    Diagnostic::warning(
                        &rules::WLC015,
                        format!("skill `{name}`: host `{host}` skipped {count} companion file(s)"),
                    )
                    .with_artifact(ArtifactKind::Skill, name)
                    .with_host(host)
                    .with_plugin(plugin),
                );
            }
            return Ok(false);
        };
        let mut requested = false;
        for (relative, candidate) in prepared.variants.select(host) {
            if let Some(candidate) = candidate {
                let slot = CompanionSlot {
                    candidate,
                    logical: relative,
                    path: skill_dir.join(relative),
                };
                requested |= self.plan_companion(site, plan, slot)?;
            } else if matches!(plan, CompanionPlan::Select(_)) {
                self.built.diags.push(diags::missing_variant(
                    host,
                    plugin,
                    &skill_dir.join(relative),
                ));
            }
        }
        Ok(requested)
    }

    fn plan_companion(
        &mut self,
        site: &ArtifactSite<'_>,
        plan: CompanionPlan<'_, '_>,
        slot: CompanionSlot<'_>,
    ) -> miette::Result<bool> {
        let (candidate, resolved) = (slot.candidate, &site.resolved);
        let source_path = filesystem_member_path(&candidate.source_path);
        let tokens = self.run.mode == CompileMode::Tokens;
        let (requested, bytes) = match plan {
            CompanionPlan::Select(_) if tokens && !candidate.is_markdown() => (false, None),
            CompanionPlan::Select(render) | CompanionPlan::Diagnose(render) => {
                let diagnose_only = matches!(plan, CompanionPlan::Diagnose(_));
                let at = RenderedAt {
                    path: &slot.path,
                    source_path: &source_path,
                    host: resolved.host_id,
                    plugin: resolved.plugin,
                };
                match self.render_companion(site, render, (candidate, &at), diagnose_only)? {
                    CompanionBytes::Stop { requested } => return Ok(requested),
                    CompanionBytes::Rendered { bytes, requested } => (requested, Some(bytes)),
                }
            },
        };
        let companion = slot.companion(site, bytes);
        let emissions = &mut self.built.emissions;
        if matches!(plan, CompanionPlan::Select(_)) && resolved.placement == Placement::Package {
            emissions.push_package_companion(companion);
        } else {
            emissions.push_companion(companion);
        }
        Ok(requested)
    }

    fn render_companion(
        &mut self,
        site: &ArtifactSite<'_>,
        render: &UnitRender<'_>,
        (candidate, at): (&CompanionCandidate, &RenderedAt<'_>),
        diagnose_only: bool,
    ) -> miette::Result<CompanionBytes> {
        if diagnose_only && !candidate.is_markdown() {
            return Ok(CompanionBytes::Stop { requested: false });
        }
        let tokens = self.run.mode == CompileMode::Tokens;
        // Checking a failed skill's companion cannot commit its dependency copies.
        let scoped = render.scoped(diagnose_only);
        let result = render::render_companion_scoped(site.artifact, candidate, &scoped);
        let requested = tokens && !scoped.lookup().last_requests().is_empty();
        if diagnose_only {
            self.roles.collect(
                self.built.tokens.as_mut(),
                render.unit,
                render.ctx.host,
                scoped.lookup(),
            );
            if result.is_ok() {
                return Ok(CompanionBytes::Stop { requested });
            }
        }
        let relevant = !tokens || requested || result.as_ref().is_err_and(required_companion_error);
        let Some(RenderedCompanion { bytes, findings }) =
            handle_companion_render(self.run.mode, self.built, result, relevant, at)?
        else {
            return Ok(CompanionBytes::Stop { requested });
        };
        let name = &site.artifact.frontmatter.name;
        for finding in findings {
            self.built
                .diags
                .push(companion_warning(finding, name, at.host, at.plugin));
        }
        Ok(CompanionBytes::Rendered { bytes, requested })
    }
}

/// What rendering one companion left: bytes to plan with, or a reason to plan nothing.
enum CompanionBytes {
    Stop { requested: bool },
    Rendered { bytes: Vec<u8>, requested: bool },
}
