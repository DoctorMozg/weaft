//! Rendering a skill together with its companions, or probing them for the `tokens` compile.

use super::context::{CompanionCx, CompanionPreparation, PreparedCompanions};
use super::prepare::{prepare_companions, take_copied_companions};
use crate::compile::findings::companion_discovery_error;
use crate::compile::locations::companion_skill_dir;
use crate::compile::mode::CompileMode;
use crate::compile::site::{ArtifactSite, CompanionPlan, UnitRender};
use crate::compile::stage::render::{render_artifact, render_artifact_body};
use weaft_core::companions;
use weaft_core::pipeline::overrides::OverrideView;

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
        let companion_requested = self.plan_companions(site, plan, copied, &prepared)?;
        self.roles
            .collect(self.built.tokens.as_mut(), unit, host, scoped.roles());
        if companion_requested {
            self.built.diags.extend(probe.errors.iter().map(|error| {
                companion_discovery_error(error, owner, &unit.project.root, resolved)
            }));
        }
        Ok(())
    }
}
