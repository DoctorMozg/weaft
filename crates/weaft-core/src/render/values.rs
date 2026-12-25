//! The values templates see: `host`, `project`, `skill` and `plugin`, and how they print.

use super::context::{PluginView, RenderCtx};
use crate::ir::{ProjectInfo, SkillMeta};
use minijinja::value::ValueKind;
use minijinja::{Error, Output, State, Value, context, escape_formatter};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt;
use weaft_hosts::capability::{Disposition, HostCapabilities, KindCapabilities};
use weaft_hosts::kind::ArtifactKind;

/// Prints literals in the lowercase form templates write them in. MiniJinja 2.24 switched to
/// Python's `True`, `False` and `None`, which would change every existing project's output.
pub(super) fn format_value(
    out: &mut Output<'_>,
    state: &State<'_, '_>,
    value: &Value,
) -> Result<(), Error> {
    match value.kind() {
        ValueKind::Bool
        | ValueKind::None
        | ValueKind::Seq
        | ValueKind::Iterable
        | ValueKind::Map => {
            escape_formatter(out, state, &Value::from(format!("{:?}", Lowercase(value))))
        },
        _ => escape_formatter(out, state, value),
    }
}

/// A value printed as MiniJinja prints it, except for the case of its literals.
pub(super) struct Lowercase<'a>(&'a Value);

impl fmt::Debug for Lowercase<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.0;
        match value.kind() {
            ValueKind::Bool => f.write_str(if value.is_true() { "true" } else { "false" }),
            ValueKind::None => f.write_str("none"),
            ValueKind::Map => {
                let mut map = f.debug_map();
                for key in value.try_iter().into_iter().flatten() {
                    let item = value.get_item(&key).unwrap_or_default();
                    map.entry(&Lowercase(&key), &Lowercase(&item));
                }
                map.finish()
            },
            // An iterable without a length may be a stream, which printing must not consume.
            ValueKind::Seq | ValueKind::Iterable if value.len().is_some() => {
                let mut list = f.debug_list();
                for item in value.try_iter().into_iter().flatten() {
                    list.entry(&Lowercase(&item));
                }
                list.finish()
            },
            _ => fmt::Debug::fmt(value, f),
        }
    }
}

/// The `{{ host.* }}` render context: host-wide facts (flattened, so
/// `host.display_name` stays addressable independently of kind), the capability cell for the
/// artifact being rendered (`host.kind.disposition`, `host.kind.format`), and a
/// `host.supports.<kind>` map answering whether the host can represent each kind.
///
/// The flattened host fields preserve the v1 template interface.
#[derive(Serialize)]
pub(super) struct HostView<'a> {
    #[serde(flatten)]
    host: &'a HostCapabilities,
    /// The capability cell for the kind currently being rendered.
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'a KindCapabilities>,
    /// `supports[k]` is true when host kind `k`'s disposition is not `Drop` — i.e. the host can
    /// represent that kind (C-TEMPLATE-CONTEXT). Keyed by the kind's canonical snake_case name.
    supports: BTreeMap<&'static str, bool>,
}

/// Build the kind-scoped `host` projection for `artifact_kind` on `host`.
pub(super) fn host_view(
    host: &HostCapabilities,
    artifact_kind: impl Into<Option<ArtifactKind>>,
) -> HostView<'_> {
    let supports = ArtifactKind::all()
        .iter()
        .map(|k| {
            let representable = host.kinds.get(*k).disposition != Disposition::Drop;
            (k.serde_name(), representable)
        })
        .collect();
    HostView {
        host,
        kind: artifact_kind.into().map(|kind| host.kinds.get(kind)),
        supports,
    }
}

/// Project metadata visible to templates. Lint-only input has no effect on rendering.
pub(super) fn project_view(project: &ProjectInfo) -> Value {
    let ProjectInfo {
        name,
        version,
        description,
        meta,
        targets,
        parameters,
        settings,
        mcp_servers,
        ignore,
        plugin,
        lint: _,
        plugins_dir: _,
        marketplace: _,
        model_profiles: _,
        template_imports: _,
        shared_resources: _,
    } = project;
    context! {
        name => name,
        version => version,
        description => description,
        meta => meta,
        targets => targets,
        parameters => parameters,
        settings => settings,
        mcp_servers => mcp_servers,
        ignore => ignore,
        plugin => plugin,
    }
}

/// Add `plugin` to a render context only inside a plugin unit, so a flat project's context is
/// unchanged and `{{ plugin.* }}` stays a strict-undefined error there.
pub(super) fn with_plugin(context: Value, plugin: Option<PluginView<'_>>) -> Value {
    match plugin {
        Some(plugin) => context! { plugin => plugin, ..context },
        None => context,
    }
}

pub(super) fn skill_context(skill: &SkillMeta, ctx: &RenderCtx<'_>) -> Value {
    with_plugin(
        context! {
            skill => skill,
            project => project_view(ctx.project),
            host => host_view(ctx.host, ArtifactKind::Skill),
            params => ctx.params,
        },
        ctx.plugin,
    )
}

#[cfg(test)]
#[path = "values_tests.rs"]
mod tests;
