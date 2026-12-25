//! Plugin hook publication (ADR-0027 D6, ADR-0028 D7): one host's translation of a Hook artifact
//! with its route accounting.

use crate::paths::filesystem_member_path;
use std::path::Path;
use weaft_core::diag::Diagnostic;
use weaft_core::hooks::{HookDocument, HookHandler, RouteAction};
use weaft_core::ir::Artifact;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::hooks::{HookDialect, TransitionAction};
use weaft_hosts::ordered_json::pointer_push;
use weaft_hosts::rules;
use weaft_targets::hooks::{
    HookContext, HookRouteNotice, HookTranslationAdvisory, HookTranslationError, RouteOutcome,
    translate,
};

/// One host's translation of one hooks.json: the bytes to emit, if any handler survives, and the
/// route notices, advisories or host-local errors it produced.
pub(crate) struct Published {
    pub output: Option<weaft_targets::hooks::TranslatedHooks>,
    pub diags: Vec<Diagnostic>,
}

/// Translate `artifact` for `host`. `source_path` is the project-relative hooks.json path.
pub(crate) fn publish(
    artifact: &Artifact,
    host: &HostCapabilities,
    plugin: Option<&str>,
    source_path: &str,
) -> miette::Result<Published> {
    let Some(dialect) = host.hook_dialect else {
        miette::bail!("`{}` places plugin hooks but has no hook dialect", host.id);
    };
    let doc = HookDocument::from_artifact(artifact)
        .ok_or_else(|| miette::miette!("`{}` is not a Hook artifact", artifact.frontmatter.name))?;
    let ctx = HookContext {
        host: host.id,
        plugin,
        source_path: Path::new(source_path),
    };
    Ok(match translate(&doc, dialect, &ctx) {
        Ok(translation) => {
            let mut diags: Vec<_> = translation.notices.iter().map(route_notice).collect();
            diags.extend(
                translation
                    .advisories
                    .iter()
                    .map(|advisory| translation_advisory(advisory, &ctx)),
            );
            Published {
                output: translation.output,
                diags,
            }
        },
        Err(errors) => Published {
            output: None,
            diags: errors
                .iter()
                .map(|error| translation_failure(error, &doc, dialect))
                .collect(),
        },
    })
}

fn route_notice(notice: &HookRouteNotice) -> Diagnostic {
    let matcher = notice
        .matcher
        .as_ref()
        .map_or_else(String::new, |matcher| format!(" matcher `{matcher}`"));
    let outcome = match &notice.outcome {
        RouteOutcome::Adapted { event } => format!("adapted to `{event}`"),
        RouteOutcome::Moved { event } => format!("moved to `{event}`"),
        RouteOutcome::Replaced {
            event,
            matcher: None,
        } => format!("replaced on `{event}`"),
        RouteOutcome::Replaced {
            event,
            matcher: Some(matcher),
        } => format!("replaced on `{event}` with matcher `{matcher}`"),
        RouteOutcome::Dropped => "withdrawn (drop)".to_owned(),
    };
    Diagnostic::warning(
        &rules::WLH005,
        format!(
            "{}: hook `{}`{matcher} at {} {outcome}",
            notice.host, notice.event, notice.pointer
        ),
    )
    .with_host(notice.host)
    .with_plugin(notice.plugin.as_deref())
    .with_location(filesystem_member_path(&notice.source_path))
}

fn translation_advisory(advisory: &HookTranslationAdvisory, ctx: &HookContext<'_>) -> Diagnostic {
    let host = ctx.host;
    let diagnostic = match advisory {
        HookTranslationAdvisory::OmittedCosmetic { pointer, key } => Diagnostic::warning(
            &rules::WLC003,
            format!(
                "{host}: hook key `{key}` at {pointer} has no field on this host and is left out"
            ),
        ),
        HookTranslationAdvisory::Empty => Diagnostic::warning(
            &rules::WLH007,
            format!("{host}: no hook handler is left for this host, so no hook file is emitted"),
        ),
    };
    diagnostic
        .with_host(host)
        .with_plugin(ctx.plugin)
        .with_location(filesystem_member_path(ctx.source_path))
}

fn translation_failure(
    error: &HookTranslationError,
    doc: &HookDocument,
    dialect: &HookDialect,
) -> Diagnostic {
    let at = if error.pointer.is_empty() {
        String::new()
    } else {
        format!(" at {}", error.pointer)
    };
    let hint = route_hint(doc, dialect, error.host, &error.pointer)
        .map_or_else(String::new, |hint| format!(" (hint: {hint})"));
    Diagnostic::error(
        &rules::WLH006,
        format!(
            "{}: hook{at} cannot be published: {}{hint}",
            error.host, error.reason
        ),
    )
    .with_host(error.host)
    .with_plugin(error.plugin.as_deref())
    .with_location(filesystem_member_path(&error.source_path))
}

/// The dialect hint of the authored route on the handler at or above `pointer`.
fn route_hint(
    doc: &HookDocument,
    dialect: &HookDialect,
    host: &str,
    pointer: &str,
) -> Option<&'static str> {
    let (event, _, handler) = handlers(doc).into_iter().find(|(_, at, _)| {
        pointer
            .strip_prefix(at.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })?;
    let (action, to) = match route(handler, host)? {
        RouteAction::Move { event } => (TransitionAction::Move, event),
        RouteAction::Replace { event, .. } => (TransitionAction::Replace, event),
        RouteAction::Drop | RouteAction::Adapt => return None,
    };
    dialect.transition(action, event, to)?.hint
}

fn route<'h>(handler: &'h HookHandler, host: &str) -> Option<&'h RouteAction> {
    handler
        .routes
        .iter()
        .find(|(id, _)| id == host)
        .map(|(_, action)| action)
}

/// Every handler in source order with its event and JSON pointer.
pub(super) fn handlers(doc: &HookDocument) -> Vec<(&str, String, &HookHandler)> {
    let mut out = Vec::new();
    for event in &doc.events {
        let event_pointer = pointer_push("/hooks", &event.name);
        for (gi, group) in event.groups.iter().enumerate() {
            let hooks = pointer_push(&pointer_push(&event_pointer, &gi.to_string()), "hooks");
            for (hi, handler) in group.handlers.iter().enumerate() {
                out.push((
                    event.name.as_str(),
                    pointer_push(&hooks, &hi.to_string()),
                    handler,
                ));
            }
        }
    }
    out
}
