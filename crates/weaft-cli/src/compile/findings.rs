//! Helpers that turn render errors, role lookups and companion failures into findings.

use super::plugin_filter::PluginFilter;
use crate::paths::filesystem_member_path;
use std::error::Error as _;
use std::path::Path;
use weaft_core::companions::{self, CompanionFinding};
use weaft_core::diag::{Diagnostic, Severity, WeftError};
use weaft_core::ir::Artifact;
use weaft_core::pipeline::resolve::Resolved;
use weaft_core::render::{self, RoleLookup};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{self, Rule};

pub(super) fn artifact_render_message(error: &WeftError) -> String {
    let WeftError::Render { source, .. } = error else {
        return error.to_string();
    };
    let expression = source
        .range()
        .and_then(|range| source.template_source()?.get(range))
        .filter(|text| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.'))
        });
    let mut message = match expression {
        Some(expression) => format!("{error}: {source} at `{expression}`"),
        None => format!("{error}: {source}"),
    };
    if let Some(error) = nested_render_error(error) {
        message.push_str(", ");
        message.push_str(&artifact_render_message(error));
    }
    message
}

pub(super) fn nested_render_error(error: &WeftError) -> Option<&WeftError> {
    let WeftError::Render { source, .. } = error else {
        return None;
    };
    let mut cause = source.source();
    while let Some(inner) = cause {
        if let Some(error @ WeftError::Render { .. }) = inner.downcast_ref::<WeftError>() {
            return Some(error);
        }
        cause = inner.source();
    }
    None
}

pub(crate) fn same_role_finding(a: &Diagnostic, b: &Diagnostic) -> bool {
    a.rule() == b.rule() && a.host == b.host && a.location == b.location && a.message == b.message
}

pub(crate) fn for_beneficiary(mut diagnostic: Diagnostic, beneficiary: Option<&str>) -> Diagnostic {
    if let Some(name) = beneficiary {
        diagnostic.message.push_str(" for beneficiary `");
        diagnostic.message.push_str(name);
        diagnostic.message.push('`');
    }
    diagnostic
}

pub(crate) fn dependency_role_findings(
    lookup: &RoleLookup<'_>,
) -> impl Iterator<Item = Diagnostic> {
    lookup.findings().into_iter().filter_map(|finding| {
        (finding.beneficiary != finding.diagnostic.plugin.as_deref())
            .then(|| for_beneficiary(finding.diagnostic, finding.beneficiary))
    })
}

pub(super) fn companion_warning(
    finding: CompanionFinding,
    name: &str,
    host: &'static str,
    plugin: Option<&str>,
) -> Diagnostic {
    let (rule, message) = match finding {
        CompanionFinding::DynamicInclude { message } => (&rules::WLT004, message),
        CompanionFinding::ConditionalInclude { message } => (&rules::WLT005, message),
        CompanionFinding::EmptyRender { message, .. } => (&rules::WLT003, message),
    };
    Diagnostic::warning(rule, message)
        .with_artifact(ArtifactKind::Skill, name)
        .with_host(host)
        .with_plugin(plugin)
}

pub(crate) fn artifact_token_render_error(
    error: &WeftError,
    artifact: &Artifact,
    resolved: &Resolved<'_>,
    root: &Path,
) -> Diagnostic {
    let path = artifact
        .source_path
        .strip_prefix(root)
        .expect("artifact source is in the project");
    companion_error(error, resolved.host_id, &filesystem_member_path(path))
        .with_plugin(resolved.plugin)
}

pub(super) fn companion_discovery_error(
    error: &WeftError,
    owner: &Artifact,
    root: &Path,
    resolved: &Resolved<'_>,
) -> Diagnostic {
    let path = match error {
        WeftError::Read { path, .. } | WeftError::Frontmatter { path, .. } => path,
        _ => &owner.source_path,
    };
    let authored = filesystem_member_path(path.strip_prefix(root).unwrap_or(path));
    companion_error(error, resolved.host_id, &authored).with_plugin(resolved.plugin)
}

pub(super) fn render_rule(error: &WeftError) -> &'static Rule {
    if render::is_raw_variant_include(error) {
        &rules::WLP019
    } else {
        &rules::WLT001
    }
}

pub(super) fn required_companion_error(error: &WeftError) -> bool {
    is_blocked_include(error) || render::is_operation_failure(error)
}

pub(super) fn is_blocked_include(error: &WeftError) -> bool {
    render::is_raw_variant_include(error) || companions::is_rejected_companion_include(error)
}

pub(super) fn companion_error(error: &WeftError, host: &'static str, path: &str) -> Diagnostic {
    if let WeftError::Render { source, .. } = error {
        let rule = render_rule(error);
        let mut message = format!("{error}: {source}");
        let mut cause = source.source();
        while let Some(inner) = cause {
            cause = inner.source();
            // The raw-variant marker is already represented by the diagnostic rule.
            if rule == &rules::WLP019 && cause.is_none() {
                break;
            }
            message.push_str(", ");
            message.push_str(&inner.to_string());
        }
        return Diagnostic::error(rule, message)
            .with_host(host)
            .with_location(path);
    }
    let (host, cause) = match error {
        WeftError::Render { host, source, .. } => (*host, source.to_string()),
        WeftError::Frontmatter { label, .. } => (host, label.clone()),
        WeftError::Read { source, .. } => (host, source.to_string()),
        _ => (host, error.to_string()),
    };
    Diagnostic::error(render_rule(error), format!("{error}: {cause}"))
        .with_host(host)
        .with_location(path)
}

/// A configurable host restriction (Pi) reported as a WLC003 error naming its leaf, so later
/// artifacts still report; any other validation error stays fatal.
pub(crate) fn restriction_finding(
    error: WeftError,
    artifact: &Artifact,
    plugin: Option<&str>,
    root: &Path,
) -> Result<Diagnostic, WeftError> {
    let (host, path) = match &error {
        WeftError::SubagentRestriction { host, .. } => (*host, None),
        WeftError::AgentOverride { host, path, .. } => (*host, Some(path.clone())),
        _ => return Err(error),
    };
    let finding = Diagnostic::error(&rules::WLC003, error.to_string())
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_host(host)
        .with_plugin(plugin)
        .with_project_source(&artifact.source_path, root);
    Ok(match path {
        Some(path) => finding.guarding(path),
        None => finding,
    })
}

/// Escalate `WLC019` guard-loss findings to errors when `--strict-migration` is active.
pub(super) fn extend_guard_findings(
    out: &mut Vec<Diagnostic>,
    findings: Vec<Diagnostic>,
    strict_migration: bool,
) {
    out.extend(findings.into_iter().map(|mut diag| {
        if strict_migration {
            diag.severity = Severity::Error;
        }
        diag
    }));
}

/// Invalid merged contributors and emitted guard-loss findings keep reporting despite `--plugin`.
pub(super) fn retains(filter: &PluginFilter, diag: &Diagnostic) -> bool {
    filter.keeps(diag) || diag.rule() == &rules::WLC016 || diag.rule() == &rules::WLC019
}

/// The drop warning for a present `(artifact, host)` pair whose cell is `Drop`, naming both
/// (C-SUPPORT-DISPOSITION).
pub(super) fn drop_warning(artifact: &Artifact, host_id: &str) -> Diagnostic {
    Diagnostic::warning(
        &rules::WLC001,
        format!(
            "{} `{}` skipped: host `{host_id}` cannot represent its kind",
            artifact.kind.serde_name(),
            artifact.frontmatter.name,
        ),
    )
    .with_artifact(artifact.kind, &artifact.frontmatter.name)
}

/// Warning emitted when `--target <host>` selects a host that a plugin unit narrowed out.
pub(super) fn target_skipped(plugin: &str, host_id: &str) -> Diagnostic {
    Diagnostic::warning(
        &rules::WLP012,
        format!("plugin `{plugin}` does not target `{host_id}`; skipped"),
    )
    .with_plugin(Some(plugin))
}
