//! Renders with access to the roles of the unit: the entry points that take a [`RoleLookup`].

use super::artifact::render_with_dispatch;
use super::dispatch::{RoleLookup, ScopedCtx};
use super::file::{
    CompanionRender, render_companion_with_dispatch, render_plugin_markdown_with_dispatch,
};
use crate::companions::CompanionCandidate;
use crate::diag::WeftError;
use crate::fs::CompanionFile;
use crate::ir::Artifact;
use std::path::Path;

/// Render an artifact with access to eligible roles in its compilation unit.
pub fn render_scoped(
    artifact: &Artifact,
    ctx: &ScopedCtx<'_>,
    lookup: &RoleLookup<'_>,
) -> Result<String, WeftError> {
    lookup.render(ctx, |dispatch| {
        render_with_dispatch(artifact, ctx, dispatch)
    })
}

/// Render a companion with the same dispatch scope as its owning skill.
pub fn render_companion_scoped(
    owner: &Artifact,
    candidate: &CompanionCandidate,
    ctx: &ScopedCtx<'_>,
    lookup: &RoleLookup<'_>,
) -> Result<CompanionRender, WeftError> {
    lookup.render(ctx, |dispatch| {
        render_companion_with_dispatch(owner, candidate, ctx, dispatch)
    })
}

/// Render plugin-root Markdown with access to eligible roles in the plugin.
pub fn render_plugin_markdown_scoped(
    file: &CompanionFile,
    ctx: &ScopedCtx<'_>,
    lookup: &RoleLookup<'_>,
) -> Result<CompanionRender, WeftError> {
    render_shared_markdown_scoped(file, ctx.source_dir, ctx, lookup)
}

/// Render shared Markdown in its consumer's context with includes rooted at the shared source.
pub fn render_shared_markdown_scoped(
    file: &CompanionFile,
    root: &Path,
    ctx: &ScopedCtx<'_>,
    lookup: &RoleLookup<'_>,
) -> Result<CompanionRender, WeftError> {
    lookup.render(ctx, |dispatch| {
        render_plugin_markdown_with_dispatch(file, root, ctx, dispatch)
    })
}
