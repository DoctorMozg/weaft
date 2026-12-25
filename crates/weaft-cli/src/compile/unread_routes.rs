//! The compiler lint for hook routes whose host never reads them.

use super::hook_publish::handlers;
use super::plugin_filter::PluginFilter;
use crate::paths::filesystem_member_path;
use weaft_core::diag::Diagnostic;
use weaft_core::hooks::{HookDocument, RouteAction};
use weaft_core::ir::Project;
use weaft_core::pipeline::resolve::{Placement, Scope, resolve};
use weaft_hosts::capability;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::ordered_json::pointer_push;
use weaft_hosts::rules;

/// Well-formed `targets.<host>` routes on selected hook sources whose host drops hooks at that
/// unit's scope: WLC003 when the route is fully known, WLC005 when no host knows its event.
pub(crate) fn unread_routes(
    project: &Project,
    filter: &PluginFilter,
    overrides: &[(String, String)],
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for unit in project.units() {
        let plugin = unit.plugin_name();
        if !filter.includes(plugin) {
            continue;
        }
        let hooks = unit
            .artifacts()
            .iter()
            .filter(|a| a.kind == ArtifactKind::Hook);
        for artifact in hooks {
            let Some(doc) = HookDocument::from_artifact(artifact) else {
                continue;
            };
            let values =
                weaft_core::params::resolve_for_selection(&unit.info().parameters, overrides);
            let source = artifact.source_path.as_path();
            let path = filesystem_member_path(source.strip_prefix(&project.root).unwrap_or(source));
            for (_, pointer, handler) in handlers(&doc) {
                for (host_id, action) in &handler.routes {
                    let Some(host) = capability::by_id(host_id) else {
                        continue;
                    };
                    // Core lint owns invalid condition diagnostics.
                    if !matches!(
                        weaft_core::render::lint_artifact_enabled_for(artifact, host, &values),
                        Ok(Some(true))
                    ) {
                        continue;
                    }
                    let placement = resolve(artifact, host, Scope::for_unit(unit)).placement;
                    if !matches!(placement, Placement::Drop | Placement::Pending) {
                        continue;
                    }
                    let at = pointer_push(&pointer_push(&pointer, "targets"), host_id);
                    let unread =
                        format!("hook route `targets.{host_id}` at {at} in {path} is unread");
                    let diagnostic = match unknown_event(action) {
                        Some(event) => Diagnostic::warning(
                            &rules::WLC005,
                            format!("{unread}, and no host knows its event `{event}`"),
                        ),
                        None => Diagnostic::warning(
                            &rules::WLC003,
                            format!("{unread}: `{host_id}` does not publish these hooks"),
                        ),
                    };
                    out.push(
                        diagnostic
                            .with_artifact(ArtifactKind::Hook, &artifact.frontmatter.name)
                            .with_host(host_id.as_str())
                            .with_plugin(plugin),
                    );
                }
            }
        }
    }
    out
}

/// The destination event of a move or replacement when no host's dialect knows it.
fn unknown_event(action: &RouteAction) -> Option<&str> {
    let event = match action {
        RouteAction::Move { event } | RouteAction::Replace { event, .. } => event,
        RouteAction::Drop | RouteAction::Adapt => return None,
    };
    let known = capability::all()
        .iter()
        .filter_map(|host| host.hook_dialect)
        .any(|dialect| dialect.event(event).is_some());
    (!known).then_some(event.as_str())
}
