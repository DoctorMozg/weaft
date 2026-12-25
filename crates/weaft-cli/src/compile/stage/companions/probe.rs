//! Rendering a skill together with its companions, or probing them for the `tokens` compile.

use super::context::{CompanionCx, CompanionPreparation, PreparedCompanions};
use super::outcome::{RenderedAt, handle_companion_render};
use super::prepare::{prepare_companions, take_copied_companions};
use crate::compile::findings::companion_discovery_error;
use crate::compile::locations::companion_skill_dir;
use crate::compile::mode::CompileMode;
use crate::compile::site::{ArtifactSite, CompanionPlan, UnitRender};
use crate::compile::stage::render::{render_artifact, render_artifact_body};
use crate::paths::filesystem_member_path;
use weaft_core::companions;
use weaft_core::pipeline::overrides::OverrideView;
use weaft_core::render;

impl CompanionCx<'_, '_> {
    /// Render a skill and plan its companions; the `tokens` compile probes directory skills instead.
    pub(in crate::compile) fn render_with_companions(
        &mut self,
        site: &ArtifactSite<'_>,
        view: &OverrideView,
        render: &UnitRender<'_>,
        selection_failed: bool,
    ) -> miette::Result<()> {
        let unit = render.unit;
        if self.run.mode == CompileMode::Tokens
            && unit.plugin.is_some()
            && companions::directory_root(unit, site.artifact).is_some()
        {
            return self.probe_token_skill(site, view, render);
        }
        // Give a reached include's render error precedence over a companion walk error.
        let prepared = prepare_companions(
            self.run.mode,
            site,
            self.run.input.sources(),
            CompanionPreparation::Render,
            selection_failed,
        )
        .map(|prepared| prepared.apply(&mut self.built.diags, &mut self.built.emissions));
        let malformed = matches!(&prepared, Ok(Some(p)) if !p.variants.errors.is_empty());
        if self.run.input.filter.includes(unit.plugin_name()) && malformed {
            return Ok(());
        }
        let plan = render_artifact(self.run, self.built, site, view, render)?;
        let copied = take_copied_companions(&mut self.built.diags, site, &render.ctx);
        if let Some(prepared) = prepared? {
            self.plan_companions(site, plan, copied, &prepared)?;
        }
        Ok(())
    }

    fn probe_token_skill(
        &mut self,
        site: &ArtifactSite<'_>,
        view: &OverrideView,
        render: &UnitRender<'_>,
    ) -> miette::Result<()> {
        let (unit, owner, resolved) = (render.unit, site.artifact, &site.resolved);
        let host = render.ctx.host;
        let root = companions::directory_root(unit, owner).expect("directory skill");
        let probe = self.run.input.sources().token_companion_probe(owner, unit);
        let prepared = PreparedCompanions {
            skill_dir: companion_skill_dir(unit, resolved, &owner.frontmatter.name),
            variants: probe.discovery.variants,
        };
        let malformed = !prepared.variants.errors.is_empty();
        self.built
            .diags
            .extend(prepared.variants.diagnostics(unit, root, Some(host.id)));

        let incomplete = malformed || !probe.errors.is_empty();
        let isolated = render.scoped(malformed);
        let scoped = UnitRender {
            index: render.index,
            unit,
            ctx: isolated.lookup().ctx_with_sources(&probe.sources),
        };
        let plan = if malformed {
            render_artifact_body(
                self.run.mode,
                &mut self.built.diags,
                self.built.tokens.as_mut(),
                site,
                &scoped,
            )?;
            CompanionPlan::Diagnose(&scoped)
        } else {
            render_artifact(self.run, self.built, site, view, &scoped)?
        };
        let plan = if incomplete {
            CompanionPlan::Diagnose(&scoped)
        } else {
            plan
        };
        let copied = take_copied_companions(&mut self.built.diags, site, &scoped.ctx);
        let mut companion_requested = self.plan_companions(site, plan, copied, &prepared)?;
        if let Some(skill_dir) = prepared
            .skill_dir
            .as_deref()
            .filter(|_| !probe.errors.is_empty())
        {
            companion_requested |= self.probe_rejected_companions(site, &scoped, skill_dir)?;
        }
        self.roles
            .collect(self.built.tokens.as_mut(), unit, host, scoped.roles());
        if companion_requested {
            self.built.diags.extend(probe.errors.iter().map(|error| {
                companion_discovery_error(error, owner, &unit.project.root, resolved)
            }));
        }
        Ok(())
    }

    /// Check Markdown companions pruned by a nested `SKILL.md` for role dispatches so `weaft
    /// tokens` reports the discovery error instead of silently omitting those roles.
    fn probe_rejected_companions(
        &mut self,
        site: &ArtifactSite<'_>,
        render: &UnitRender<'_>,
        skill_dir: &std::path::Path,
    ) -> miette::Result<bool> {
        let (unit, owner, resolved) = (render.unit, site.artifact, &site.resolved);
        let host = render.ctx.host;
        let Some(pruned) = self
            .run
            .input
            .sources()
            .rejected_companion_probe(owner, unit, host.id)
        else {
            return Ok(false);
        };
        let mut requested = false;
        for candidate in &pruned.candidates {
            let isolated = render.scoped(true);
            let scoped = isolated.lookup().ctx_with_sources(&pruned.sources);
            let result = render::render_companion_scoped(owner, candidate, &scoped);
            if scoped.lookup().last_requests().is_empty() {
                continue;
            }
            requested = true;
            self.roles
                .collect(self.built.tokens.as_mut(), unit, host, scoped.lookup());
            if result.is_ok() {
                continue;
            }
            let source_path = filesystem_member_path(&candidate.source_path);
            let path = skill_dir.join(&candidate.relative_path);
            let at = RenderedAt {
                path: &path,
                source_path: &source_path,
                host: resolved.host_id,
                plugin: resolved.plugin,
            };
            handle_companion_render(self.run.mode, self.built, result, true, &at)?;
        }
        Ok(requested)
    }
}
