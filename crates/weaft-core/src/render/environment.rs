//! Builds the minijinja environment one artifact renders in.
//!
//! **Loader root** is per-skill-type: flat skills (`skills/name.md`) use the project root;
//! directory skills (`skills/name/SKILL.md`) use the skill's own directory so that
//! `{% include "phases/..." %}` paths resolve relative to the skill.
//!
//! **Fragment pre-registration**: at environment setup, all files under `fragments/` at
//! the project root are registered as named templates (e.g. `"fragments/footer.md.j2"`).
//! Named templates resolve before the loader, so `{% include "fragments/..." %}` works
//! from both flat and directory skills, and flat-skill output is byte-identical before
//! and after this change.
//!
//! `UndefinedBehavior::Strict` is set — a `{{ host.* }}` typo is a hard error by design.

use super::condition::expression_environment;
use super::context::RenderCtx;
use super::error::{raw_variant_error, render_error};
use super::loader::{
    DeferredFragment, prepare_template, read_contained_template, register_fragments,
    template_loader,
};
use crate::diag::WeftError;
use crate::fragments::check_fragment_root;
use crate::source_text::frontmatter::declares_when;
use crate::source_text::template_tags::INCLUDE_GUARD;
use crate::template_imports;
use minijinja::value::DynObject;
use minijinja::{Environment, Error, ErrorKind, State, Value};
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The built-in `ask` macro. Skills and subagents get the import auto-prepended by the
/// compiler, so their bodies call `{{ ask("...", ...) }}` directly with no manual import.
/// Instructions still import it explicitly with `{% from "weaft/ask.j2" import ask %}`.
/// Registered as a borrowed template, which minijinja resolves *before* consulting the
/// project-root loader — so it coexists with `{% include "fragments/..." %}` without
/// shadowing project files.
pub(super) const ASK_J2: &str = include_str!("templates/ask.j2");

/// The auto-prepended import that makes the [`ASK_J2`] `ask` macro callable without a manual
/// `{% from ... %}` in skill and subagent bodies. The `{%- -%}` whitespace control is load-bearing:
/// a bare `{% %}` tag leaves the trailing newline in place, leaking a leading `\n` into every
/// rendered artifact; the trimming variant renders to an empty string so output stays byte-identical
/// to rendering the body alone.
pub(super) const ASK_IMPORT: &str = "{%- from \"weaft/ask.j2\" import ask -%}";
pub(super) const DISPATCH_IMPORT: &str = "{%- from \"weaft/dispatch.j2\" import dispatch -%}";

pub(super) fn check_include(
    state: &State<'_, '_>,
    argument: Value,
    annotations: &Mutex<BTreeSet<String>>,
) -> Result<Value, Error> {
    // MiniJinja tries iterable choices in order, and stops at the first existing template.
    let object = argument.as_object();
    let choices = object
        .and_then(DynObject::try_iter)
        .into_iter()
        .flatten()
        .chain(object.is_none().then(|| argument.clone()));
    for choice in choices {
        let Some(name) = choice.as_str() else {
            break;
        };
        let template = state.get_template(name);
        if annotations
            .lock()
            .expect("annotation index poisoned")
            .contains(name)
        {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!(
                    "included template `{name}` declares `when:`; use a caller-side {{% if %}} guard instead"
                ),
            ));
        }
        match template {
            Ok(_) => break,
            Err(err) if err.kind() == ErrorKind::TemplateNotFound => {},
            Err(err) => return Err(err),
        }
    }
    Ok(argument)
}

/// Build a minijinja environment whose loader is rooted at `loader_root` and whose named-template
/// table is pre-seeded from `project_root/fragments/`.
///
/// `loader_root` serves `{% include "phases/..." %}` (relative to a directory skill, or the
/// project root for flat sources). Eligible files under `project_root/fragments/` are keyed by
/// their project-root-relative, forward-slash paths, so
/// `{% include "fragments/..." %}` resolves via the table for both flat and directory skills —
/// named templates resolve before the loader is consulted. A missing `fragments/` directory is not
/// an error; a read failure on a file that exists is (ADR-0007 §4).
pub(super) fn environment(
    loader_root: &Path,
    ctx: &RenderCtx<'_>,
) -> Result<Environment<'static>, WeftError> {
    render_environment(
        loader_root,
        ctx,
        (loader_root != ctx.source_dir).then_some((ctx.source_dir, false)),
    )
}

pub(super) fn render_environment(
    loader_root: &Path,
    ctx: &RenderCtx<'_>,
    local_boundary: Option<(&Path, bool)>,
) -> Result<Environment<'static>, WeftError> {
    let project_root = ctx.project_root;
    let enforce_containment = ctx.project.plugins_dir.is_some();
    let host = ctx.host.id;
    let mut env = expression_environment(host);
    env.set_keep_trailing_newline(true);
    // A parse error here is a weaft bug, not user input — fail loudly at first render.
    env.add_template(template_imports::ASK_NAME, ASK_J2)
        .expect("built-in weaft/ask.j2 macro template must compile");
    check_fragment_root(project_root, enforce_containment).map_err(|source| {
        let error = Error::new(ErrorKind::InvalidOperation, source.to_string()).with_source(source);
        render_error(host, "fragments", error)
    })?;
    let deferred = register_fragments(&mut env, ctx)?;
    let containment_root = local_boundary
        .map(|(path, plugin_file)| (path.to_owned(), plugin_file))
        .or_else(|| enforce_containment.then(|| (project_root.to_owned(), false)));
    let loader = template_loader(loader_root, containment_root, ctx);
    let annotations = Arc::new(Mutex::new(BTreeSet::new()));
    let loader_annotations = Arc::clone(&annotations);
    env.set_loader(move |name| {
        if name == "weaft/ops.j2" {
            return Ok(Some(
                concat!(
                    include_str!("templates/ops.j2"),
                    "\n",
                    include_str!("templates/workflow.j2")
                )
                .to_owned(),
            ));
        }
        let source = match deferred.get(name) {
            Some(DeferredFragment::Variant(target)) => return Err(raw_variant_error(name, target)),
            Some(DeferredFragment::Rejected(rejected)) => {
                return Err(rejected.clone().into_template_error());
            },
            Some(DeferredFragment::Guarded(body)) => Some(Cow::Borrowed(body.as_str())),
            Some(DeferredFragment::Selected(path)) => {
                read_contained_template(path)?.map(Cow::Owned)
            },
            Some(DeferredFragment::Unavailable) => None,
            None => loader(name)?.map(Cow::Owned),
        };
        Ok(source.map(|body| {
            if declares_when(&body) {
                loader_annotations
                    .lock()
                    .expect("annotation index poisoned")
                    .insert(name.to_owned());
            }
            prepare_template(body).into_owned()
        }))
    });
    env.add_filter(
        INCLUDE_GUARD,
        move |state: &State<'_, '_>, argument: Value| check_include(state, argument, &annotations),
    );
    Ok(env)
}

pub(super) fn render_body(
    env: &Environment<'_>,
    (host, label): (&'static str, &str),
    body: &str,
    ctx: Value,
) -> Result<String, WeftError> {
    let body = format!("{}{body}", template_imports::OPERATIONS_PRELUDE);
    let body = prepare_template(body.into());
    env.template_from_str(&body)
        .and_then(|template| template.render(ctx))
        .map_err(|source| render_error(host, label, source))
}

#[cfg(test)]
#[path = "environment_tests.rs"]
mod tests;
