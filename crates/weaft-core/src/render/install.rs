//! Registers the operation functions and the `dispatch` macro in a render environment.

use super::context::RenderCtx;
use super::dispatch::{DispatchRun, DispatchSite};
use super::operations::{self, Caller};
use crate::fs::relative_display;
use crate::template_imports;
use minijinja::Environment;
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;

pub(super) const DISPATCH_NAME: &str = "weaft/dispatch.j2";
pub(super) const DISPATCH_J2: &str = include_str!("templates/dispatch.j2");

pub(super) fn install_dispatch(
    env: &mut Environment<'static>,
    (source, caller): (&Path, &str),
    ctx: &RenderCtx<'_>,
    owner: Caller<'_>,
    dispatch: Option<&DispatchRun>,
) {
    let kind = owner.kind;
    operations::register(env, ctx, owner, dispatch);
    template_imports::register_operations(env, &ctx.project.template_imports);
    if !ctx.project.template_imports.is_empty() {
        template_imports::register(env, &ctx.project.template_imports);
    }
    env.add_template(DISPATCH_NAME, DISPATCH_J2)
        .expect("built-in dispatch macro template must compile");
    if ctx.host.id == "codex" {
        let site = DispatchSite {
            host: ctx.host.id,
            caller: caller.to_owned(),
            source: relative_display(ctx.project_root, source),
            in_skill: kind == ArtifactKind::Skill,
        };
        let dispatch = dispatch.cloned();
        env.add_function("weaft_codex_dispatch", move |role: String| {
            let run = dispatch
                .as_ref()
                .ok_or_else(|| site.error("missing role lookup context"))?;
            run.launch(&role, &site)
        });
    }
}
