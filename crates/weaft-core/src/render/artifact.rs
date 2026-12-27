//! Renders one skill, subagent or instruction body in its kind-scoped context.

use super::context::RenderCtx;
use super::dispatch::DispatchRun;
use super::environment::{
    ASK_IMPORT, DISPATCH_IMPORT, environment, render_body, render_environment,
};
use super::install::install_dispatch;
use super::loader::skill_loader_root;
use super::operations::Caller;
use super::read_companion::{CompanionReader, CompanionTemplate};
use super::values::{host_view, project_view, skill_context, with_plugin};
use crate::diag::WeftError;
use crate::ir::{Agent, Artifact, Skill};
use crate::template_imports;
use minijinja::context;
use std::borrow::Cow;
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;

/// Render a skill body. Templates see `skill`, `project`, `host`, and `params`; `host` is the
/// [`HostView`] projection scoped to the `Skill` kind cell.
pub(super) fn render_skill_with_dispatch(
    (skill, owner): (&Skill, Option<&Artifact>),
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<String, WeftError> {
    let loader_root = skill_loader_root(&skill.source_path, ctx.source_dir);
    let mut env = environment(loader_root, ctx)?;
    let context = skill_context(&skill.frontmatter, ctx);
    let companions = owner.and_then(|owner| {
        CompanionReader::new(owner, ctx, CompanionTemplate::skill(ctx, context.clone()))
    });
    install_dispatch(
        &mut env,
        (&skill.source_path, &skill.frontmatter.name),
        ctx,
        Caller {
            kind: ArtifactKind::Skill,
            name: &skill.frontmatter.name,
            companions,
        },
        dispatch,
    );
    let prelude = template_imports::prelude(&ctx.project.template_imports);
    let body = format!("{ASK_IMPORT}{DISPATCH_IMPORT}{prelude}\n{}", skill.body);
    render_body(&env, (ctx.host.id, &skill.frontmatter.name), &body, context)
}

pub(super) fn agent_local_containment<'a>(ctx: &RenderCtx<'a>) -> Option<&'a Path> {
    let placement = ctx
        .host
        .kinds
        .get(ArtifactKind::Subagent)
        .plugin
        .disposition;
    (ctx.plugin.is_some() && placement == weaft_hosts::capability::PluginDisposition::ReferenceFile)
        .then_some(ctx.source_dir)
}

/// Render a subagent body. Templates see `agent`, `project`, `host`, and `params`; `host` is the
/// [`HostView`] projection scoped to the `Subagent` kind cell.
pub(super) fn render_agent_with_dispatch(
    agent: &Agent,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<String, WeftError> {
    let boundary = agent_local_containment(ctx).map(|path| (path, false));
    let mut env = render_environment(ctx.source_dir, ctx, boundary)?;
    install_dispatch(
        &mut env,
        (&agent.source_path, &agent.frontmatter.name),
        ctx,
        Caller {
            kind: ArtifactKind::Subagent,
            name: &agent.frontmatter.name,
            companions: None,
        },
        dispatch,
    );
    let context = context! {
        agent => &agent.frontmatter,
        project => project_view(ctx.project),
        host => host_view(ctx.host, ArtifactKind::Subagent),
        params => ctx.params,
    };
    let prelude = template_imports::prelude(&ctx.project.template_imports);
    let body = format!("{ASK_IMPORT}{DISPATCH_IMPORT}{prelude}\n{}", agent.body);
    let context = with_plugin(context, ctx.plugin);
    render_body(&env, (ctx.host.id, &agent.frontmatter.name), &body, context)
}

/// Render an instruction body. Unlike skills/subagents an instruction carries no kind-specific
/// frontmatter object, so templates see only `project`, `host`, and `params`. The body is real
/// prose (parsed from `instructions/*.md`) that the matrix merges into a shared file
/// (`AGENTS.md` / `CLAUDE.md`), so it must be rendered, not discarded.
pub(super) fn render_instruction(
    artifact: &Artifact,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<String, WeftError> {
    let mut env = environment(ctx.source_dir, ctx)?;
    install_dispatch(
        &mut env,
        (&artifact.source_path, &artifact.frontmatter.name),
        ctx,
        Caller {
            kind: artifact.kind,
            name: &artifact.frontmatter.name,
            companions: None,
        },
        dispatch,
    );
    let context = context! {
        project => project_view(ctx.project),
        host => host_view(ctx.host, ArtifactKind::Instruction),
        params => ctx.params,
    };
    let context = with_plugin(context, ctx.plugin);
    let prelude = template_imports::prelude(&ctx.project.template_imports);
    let body = if prelude.is_empty() {
        Cow::Borrowed(artifact.body.as_str())
    } else {
        Cow::Owned(format!("{prelude}{{# #}}{}", artifact.body))
    };
    render_body(
        &env,
        (ctx.host.id, &artifact.frontmatter.name),
        &body,
        context,
    )
}

/// Render file-backed prose with its kind-scoped context, preserving authored trailing newlines as
/// LF unless the template trims them. Config-only kinds have no body.
pub fn render(artifact: &Artifact, ctx: &RenderCtx<'_>) -> Result<String, WeftError> {
    render_with_dispatch(artifact, ctx, None)
}

pub(crate) fn render_with_dispatch(
    artifact: &Artifact,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<String, WeftError> {
    if ctx.sources().is_literal_markdown(&artifact.source_path) {
        return Ok(artifact.body.replace("\r\n", "\n"));
    }
    match artifact.kind {
        ArtifactKind::Skill => {
            let skill = Skill {
                frontmatter: artifact.frontmatter.to_skill_meta(),
                body: artifact.body.clone(),
                source_path: artifact.source_path.clone(),
            };
            render_skill_with_dispatch((&skill, Some(artifact)), ctx, dispatch)
        },
        ArtifactKind::Subagent => {
            let agent = Agent {
                frontmatter: artifact.frontmatter.to_agent_meta(),
                body: artifact.body.clone(),
                source_path: artifact.source_path.clone(),
            };
            render_agent_with_dispatch(&agent, ctx, dispatch)
        },
        ArtifactKind::Instruction => render_instruction(artifact, ctx, dispatch),
        ArtifactKind::Command
        | ArtifactKind::McpServer
        | ArtifactKind::Settings
        | ArtifactKind::Plugin
        | ArtifactKind::Hook
        | ArtifactKind::Ignore => Ok(String::new()),
    }
}

#[cfg(test)]
#[path = "artifact_tests.rs"]
mod tests;
