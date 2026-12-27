//! Rendering one artifact and emitting its file.

use crate::compile::findings::{
    artifact_render_message, artifact_token_render_error, is_blocked_include, nested_render_error,
    render_rule,
};
use crate::compile::locations::source_entry;
use crate::compile::mode::{CompileMode, HostRun};
use crate::compile::site::{ArtifactSite, CompanionPlan, UnitRender};
use crate::compile::state::{Built, TokenState, retain_dependency_parameter_error};
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::pipeline::map::map_fields;
use weaft_core::pipeline::overrides::OverrideView;
use weaft_core::pipeline::resolve::Placement;
use weaft_core::render;
use weaft_hosts::kind::ArtifactKind;
use weaft_targets::InlineArtifact;

/// The body of `site`'s artifact, or `None` when a handled failure left no body to emit.
pub(in crate::compile) fn render_artifact_body(
    mode: CompileMode,
    diags: &mut Vec<Diagnostic>,
    tokens: Option<&mut TokenState>,
    site: &ArtifactSite<'_>,
    render: &UnitRender<'_>,
) -> Result<Option<String>, WeftError> {
    let (artifact, resolved) = (site.artifact, &site.resolved);
    match render::render_scoped(artifact, &render.ctx) {
        Ok(body) => Ok(Some(body)),
        Err(error) if retain_dependency_parameter_error(tokens, &error) => Ok(None),
        Err(error @ WeftError::Render { host, .. }) => {
            let diagnose = mode.collects_render_errors() || render::is_raw_variant_include(&error);
            let relevant = mode != CompileMode::Tokens
                || resolved.is_reference_file()
                || (resolved.plugin.is_some() && is_blocked_include(&error))
                || !render.roles().last_requests().is_empty();
            if relevant && (diagnose || nested_render_error(&error).is_some()) {
                let finding = if mode == CompileMode::Tokens && resolved.plugin.is_some() {
                    artifact_token_render_error(&error, artifact, resolved, render.ctx.project_root)
                } else {
                    Diagnostic::error(render_rule(&error), artifact_render_message(&error))
                        .with_artifact(artifact.kind, &artifact.frontmatter.name)
                        .with_host(host)
                        .with_plugin(resolved.plugin)
                };
                diags
                    .push(finding.with_help("check `host.*` references and `{% include %}` paths"));
            }
            if diagnose { Ok(None) } else { Err(error) }
        },
        Err(error @ WeftError::Read { .. }) if mode == CompileMode::Tokens => {
            if resolved.is_reference_file() {
                diags.push(artifact_token_render_error(
                    &error,
                    artifact,
                    resolved,
                    render.ctx.project_root,
                ));
            }
            Ok(None)
        },
        Err(error) => Err(error),
    }
}

/// Render `site`'s artifact, map its fields and emit it, inline or as a file.
pub(in crate::compile) fn render_artifact<'a, 'ctx>(
    run: &HostRun<'_>,
    built: &mut Built,
    site: &ArtifactSite<'_>,
    view: &OverrideView,
    render: &'a UnitRender<'ctx>,
) -> miette::Result<CompanionPlan<'a, 'ctx>> {
    let (artifact, resolved) = (site.artifact, &site.resolved);
    let tokens = built.tokens.as_mut();
    let Some(body) = render_artifact_body(run.mode, &mut built.diags, tokens, site, render)? else {
        return Ok(CompanionPlan::Diagnose(render));
    };
    let mut mapped = map_fields(resolved, artifact, view, run.target.field_transforms());
    if let Some(profile) =
        weaft_core::profiles::resolve(artifact, render.ctx.project, render.ctx.host, view)
            .map_err(|e| miette::miette!("{e}"))?
    {
        profile.apply(&mut mapped, render.ctx.host);
    }
    if run.mode == CompileMode::Lint
        && artifact.kind == ArtifactKind::Skill
        && run.input.filter.includes(site.unit.plugin_name())
    {
        let host = run.host();
        let inline_without_companions = resolved.placement == Placement::Inline
            && !resolved.ships_companions(host)
            && weaft_core::companions::directory_root(site.unit, artifact).is_some();
        let source = source_entry(artifact, render.ctx.project_root)?;
        let findings = weaft_lint::check_rendered_skill_paths(
            host,
            &source.source_path,
            &body,
            inline_without_companions,
        );
        built.diags.extend(findings.into_iter().map(|finding| {
            Diagnostic::embedded_warning(finding.rule(), finding.message)
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_host(host.id)
                .with_plugin(site.unit.plugin_name())
                .with_source_location(finding.path)
        }));
    }
    if resolved.placement == Placement::Inline {
        if let Some(plugin) = resolved.plugin {
            built.emissions.push_inline(
                plugin,
                InlineArtifact {
                    kind: artifact.kind,
                    name: artifact.frontmatter.name.clone(),
                    description: artifact.frontmatter.description.clone(),
                    body,
                    fields: mapped,
                },
            );
        }
        return Ok(CompanionPlan::Select(render));
    }

    let framed = run.target.frame_artifact(resolved, mapped, &body);
    let file = run
        .target
        .emit_artifact(resolved, &artifact.frontmatter.name, framed);
    built.emissions.push_emitted(
        resolved,
        file,
        source_entry(artifact, render.ctx.project_root)?,
    );
    Ok(CompanionPlan::Select(render))
}
