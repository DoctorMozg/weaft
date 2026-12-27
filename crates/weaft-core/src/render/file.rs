//! Renders companion files and plugin-root Markdown in their owner's context.

use super::condition::condition_holds;
use super::context::RenderCtx;
use super::dispatch::DispatchRun;
use super::environment::{DISPATCH_IMPORT, environment, render_environment};
use super::error::render_error;
use super::install::install_dispatch;
use super::loader::{check_standalone_markdown, skill_loader_root};
use super::operations::Caller;
use super::read_companion::{CompanionReader, CompanionTemplate};
use super::values::{host_view, project_view, skill_context, with_plugin};
use crate::companions::{CompanionCandidate, CompanionFinding};
use crate::diag::WeftError;
use crate::fs::{CompanionFile, normalize_root, relative_display};
use crate::ir::Artifact;
use crate::source_text::frontmatter::companion_header;
use minijinja::{Error, ErrorKind, Value, context};
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;

#[derive(Debug)]
pub enum CompanionRender {
    Emitted {
        bytes: Vec<u8>,
        findings: Vec<CompanionFinding>,
    },
    Omitted {
        when: String,
    },
}

/// Render one discovered candidate in the owning skill's compiler-provided context.
pub fn render_companion(
    owner: &Artifact,
    candidate: &CompanionCandidate,
    ctx: &RenderCtx<'_>,
) -> Result<CompanionRender, WeftError> {
    render_companion_with_dispatch(owner, candidate, ctx, None)
}

pub(super) fn render_companion_with_dispatch(
    owner: &Artifact,
    candidate: &CompanionCandidate,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<CompanionRender, WeftError> {
    let relative = relative_display(Path::new(""), &candidate.relative_path);
    let label = format!("{}/{relative}", owner.frontmatter.name);
    let skills_dir = ctx.source_dir.join(ArtifactKind::Skill.as_str());
    if owner.source_path.strip_prefix(ctx.project_root).ok()
        != Some(candidate.owner_source_path.as_path())
        || owner.source_path.parent().and_then(Path::parent) != Some(skills_dir.as_path())
    {
        let message = format!(
            "companion was discovered for owner `{}`, got skill `{}` in unit `{}`",
            candidate.owner_source_path.display(),
            relative_display(ctx.project_root, &owner.source_path),
            normalize_root(ctx.source_dir).display(),
        );
        let error = Error::new(ErrorKind::InvalidOperation, message);
        return Err(render_error(ctx.host.id, &label, error));
    }
    if !candidate.is_markdown() || ctx.sources().is_literal_markdown(&candidate.file.authored) {
        return Ok(CompanionRender::Emitted {
            bytes: candidate.read_bytes()?,
            findings: Vec::new(),
        });
    }
    check_standalone_markdown(
        &candidate.file,
        (ctx.sources(), ctx.project_root, ctx.host.id),
    )?;
    let bytes = candidate.read_bytes()?;
    let skill = owner.frontmatter.to_skill_meta();
    render_file_markdown(
        (&candidate.source_path, &label),
        &bytes,
        ctx,
        FileTemplate::Skill {
            owner,
            context: skill_context(&skill, ctx),
        },
        dispatch,
    )
}

/// Render an eligible standalone plugin-root Markdown file in its owning plugin's context.
pub fn render_plugin_markdown(
    file: &CompanionFile,
    ctx: &RenderCtx<'_>,
) -> Result<CompanionRender, WeftError> {
    render_plugin_markdown_with_dispatch(file, ctx.source_dir, ctx, None)
}

pub(super) fn render_plugin_markdown_with_dispatch(
    file: &CompanionFile,
    root: &Path,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<CompanionRender, WeftError> {
    if ctx.sources().is_literal_markdown(&file.authored) {
        return Ok(CompanionRender::Emitted {
            bytes: file.read_bytes()?,
            findings: Vec::new(),
        });
    }
    check_standalone_markdown(file, (ctx.sources(), ctx.project_root, ctx.host.id))?;
    let bytes = file.read_bytes()?;
    let source = file
        .authored
        .strip_prefix(ctx.project_root)
        .unwrap_or(&file.authored);
    let label = relative_display(ctx.project_root, &file.authored);
    let context = with_plugin(
        context! {
            project => project_view(ctx.project),
            host => host_view(ctx.host, None),
            params => ctx.params,
        },
        ctx.plugin,
    );
    render_file_markdown(
        (source, &label),
        &bytes,
        ctx,
        FileTemplate::Plugin { context, root },
        dispatch,
    )
}

pub(super) enum FileTemplate<'a> {
    Skill { owner: &'a Artifact, context: Value },
    Plugin { context: Value, root: &'a Path },
}

impl<'a> FileTemplate<'a> {
    fn site(&self, label: &'a str) -> (ArtifactKind, &'a str) {
        match self {
            Self::Plugin { .. } => (ArtifactKind::Plugin, label),
            Self::Skill { owner, .. } => (ArtifactKind::Skill, &owner.frontmatter.name),
        }
    }
}

pub(super) fn render_file_markdown(
    (source_path, label): (&Path, &str),
    bytes: &[u8],
    ctx: &RenderCtx<'_>,
    template: FileTemplate<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<CompanionRender, WeftError> {
    let source = std::str::from_utf8(bytes).map_err(|source| WeftError::Read {
        path: ctx.project_root.join(source_path),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, source),
    })?;
    let (when, body) = companion_header(source_path, source)?;
    let (kind, name) = template.site(label);
    let (mut env, template, companions) = match template {
        FileTemplate::Skill { owner, context } => {
            let env = environment(skill_loader_root(&owner.source_path, ctx.source_dir), ctx)?;
            let template = CompanionTemplate::skill(ctx, context);
            let companions = CompanionReader::new(owner, ctx, template.clone());
            (env, template, companions)
        },
        FileTemplate::Plugin { context, root } => {
            let env = render_environment(root, ctx, Some((root, true)))?;
            let template = CompanionTemplate::new(DISPATCH_IMPORT, ctx, context);
            (env, template, None)
        },
    };
    if let Some(when) = when {
        let params = Value::from_serialize(ctx.params);
        if !condition_holds(ctx.host, label, &when, &params)? {
            return Ok(CompanionRender::Omitted { when });
        }
    }
    install_dispatch(
        &mut env,
        (source_path, label),
        ctx,
        Caller {
            kind,
            name,
            companions,
        },
        dispatch,
    );
    let (rendered, finding) = template.render(&env, (ctx.host.id, label), body)?;
    Ok(CompanionRender::Emitted {
        bytes: rendered.into_bytes(),
        findings: finding.into_iter().collect(),
    })
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
