//! Registers a body's operation functions in its environment.

use super::super::context::RenderCtx;
use super::super::dispatch::DispatchRun;
use super::super::error::invalid;
use super::site::{Caller, Site};
use minijinja::value::Kwargs;
use minijinja::{Environment, Error, State};
use std::sync::Arc;
use weaft_hosts::operations;

fn register_companion(env: &mut Environment<'static>, site: &Arc<Site>) {
    let s = site.clone();
    env.add_function("_ops_companion", move |state: &State<'_, '_>, path: &str| {
        s.companions
            .as_ref()
            .ok_or_else(|| {
                invalid(format!(
                    "{}: read_companion works only in a directory skill, its companions and the fragments they use",
                    s.host.id
                ))
            })?
            .read(state, path)
    });
}

pub(crate) fn register(
    env: &mut Environment<'static>,
    ctx: &RenderCtx<'_>,
    caller: Caller<'_>,
    dispatch: Option<&DispatchRun>,
) {
    let id = ctx.host.id;
    let site = Arc::new(Site::new(ctx, caller, dispatch));
    register_companion(env, &site);
    let s = site.clone();
    env.add_function("_ops_supports", move |op: &str| s.supports(op));
    env.add_function("_ops_error", move |message: String| -> Result<(), Error> {
        Err(invalid(format!("{id}: {message}")))
    });
    let s = site.clone();
    env.add_function("_ops_warn", move |message: String| s.warn(message));
    let s = site.clone();
    env.add_function("_ops_tool", move |name: &str, kwargs: Kwargs| {
        let fallback: Option<String> = kwargs.get("fallback")?;
        kwargs.assert_all_used()?;
        s.tool(name)?
            .map(str::to_owned)
            .or(fallback)
            .ok_or_else(|| invalid(format!("{id}: unavailable tool {name:?}")))
    });
    let s = site.clone();
    env.add_function("_ops_tool_label", move |name: &str, kwargs: Kwargs| {
        let fallback: Option<String> = kwargs.get("fallback")?;
        kwargs.assert_all_used()?;
        s.supports(name)?;
        let label = match (s.host.id, name) {
            ("antigravity", "ask_user") => Some("ask_question"),
            ("antigravity", "tool_search") => Some("tool_search"),
            _ => operations::tool_name(&s.host, name),
        };
        label
            .map(str::to_owned)
            .or(fallback)
            .ok_or_else(|| invalid(format!("{id}: no tool label for {name:?}")))
    });
    let s = site.clone();
    env.add_function("_ops_profile", move |role: Option<&str>| s.profile(role));
    let s = site.clone();
    env.add_function("_ops_tier_model", move |tier: &str| s.tier_model(tier));
    let s = site.clone();
    env.add_function("_ops_location", move |name: &str, scope: &str| {
        s.location(name, scope)
    });
    let s = site.clone();
    env.add_function("_ops_available", move |kind: &str, key: &str| {
        s.lookup(kind, key, "query")
    });
    env.add_function("_ops_lookup", move |kind: &str, key: &str, mode: &str| {
        site.lookup(kind, key, mode)
    });
}
