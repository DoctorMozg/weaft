//! Lint passes. Each pass is a free function returning `Vec<Diagnostic>`, and [`run`] aggregates
//! them all.
//!
//! Layers, each importing only the ones before it: `hosts`, `target_ids` -> `conditions`, `fields`
//! -> the passes (`ask_user`, `budget`, `config`, `layout`, `plugin`, `portable`, `represented`,
//! `required`, `targets`, `unknown_field`, `unused`) -> `effective`, `field_findings` -> this file.

pub mod ask_user;
pub mod budget;
mod conditions;
mod config;
mod effective;
mod field_findings;
mod fields;
mod hosts;
pub mod layout;
pub mod plugin;
mod portable;
mod represented;
pub mod required;
mod target_ids;
pub mod targets;
mod unknown_field;
pub mod unused;

pub use self::field_findings::reached_role_field_findings;
pub use self::hosts::{HostView, artifact_hosts, project_hosts};

use self::conditions::{Conditions, LintScope};
use self::effective::effective_overrides;
use self::field_findings::field_findings;
use self::hosts::registered_host;
use crate::companions::SourceDiscovery;
use crate::diag::{Diagnostic, Severity};
use crate::ir::Project;
use std::collections::HashSet;

/// One lint run: the project, how to filter and escalate its findings, and the environment
/// (`--param` overrides and the compiler's host view) the passes see.
#[derive(Clone, Copy)]
pub struct LintRequest<'a> {
    pub project: &'a Project,
    pub strict: bool,
    /// Keeps only diagnostics whose plugin it accepts.
    pub include: &'a dyn Fn(Option<&str>) -> bool,
    /// Shared by the budget and unused-parameter passes so one run walks the project once.
    pub sources: &'a SourceDiscovery,
    /// The compiler's selected view of each declared host.
    pub host_view: HostView<'a>,
    /// Parsed `--param` overrides.
    pub overrides: &'a [(String, String)],
}

/// Run the lint passes, apply strict escalation, apply the manifest lint configuration, and keep
/// only diagnostics whose plugin satisfies `include` (`None` for flat/project-level units and
/// untagged warnings must return `true`). Parse-time warnings (`project.warnings`) come first.
pub fn run(
    project: &Project,
    strict: bool,
    include: &dyn Fn(Option<&str>) -> bool,
) -> Vec<Diagnostic> {
    let mut out = collect(project, strict, include, &SourceDiscovery::new(project));
    apply_config(project, &mut out);
    out
}

/// Collect core findings before selector overrides are applied. Budget and unused-parameter lint
/// share the caller's `sources`, so one invocation walks the project once.
pub fn collect(
    project: &Project,
    strict: bool,
    include: &dyn Fn(Option<&str>) -> bool,
    sources: &SourceDiscovery,
) -> Vec<Diagnostic> {
    collect_with_host_view(project, strict, include, sources, &registered_host)
}

/// Collect findings using the compiler's selected view of each declared host.
/// The resolver receives the host after declaration and flavor selection.
pub fn collect_with_host_view(
    project: &Project,
    strict: bool,
    include: &dyn Fn(Option<&str>) -> bool,
    sources: &SourceDiscovery,
    host_view: HostView<'_>,
) -> Vec<Diagnostic> {
    collect_with_params(LintRequest {
        project,
        strict,
        include,
        sources,
        host_view,
        overrides: &[],
    })
}

/// [`collect_with_host_view`] for one environment: `request.overrides` are parsed `--param` values.
pub fn collect_with_params(request: LintRequest<'_>) -> Vec<Diagnostic> {
    let LintRequest {
        project,
        strict,
        include,
        sources,
        host_view,
        overrides,
    } = request;
    let mut conditions = Conditions::evaluate_with_params(project, host_view, include, overrides);
    let condition_errors = std::mem::take(&mut conditions.errors);
    let lint = LintScope {
        host_view,
        conditions: &conditions,
    };
    let mut out = project.warnings.clone();
    out.extend(plugin::check(project));
    out.extend(required::check_with_overrides(project, overrides));
    out.extend(targets::check_with_scope(project, lint));
    out.extend(layout::check(project));
    out.extend(ask_user::check_with_scope(project, lint));
    out.extend(portable::check_with_overrides(project, overrides));
    out.retain(|d| include(d.plugin.as_deref()));
    out.extend(condition_errors);
    out.extend(field_findings(project, include, lint, |unit, artifact| {
        represented::check_artifact_for_hosts(unit, artifact, lint, |_| true)
    }));
    out.extend(field_findings(
        project,
        include,
        lint,
        unknown_field::check_artifact,
    ));
    // Selected overrides and mapped values never render, so a broken body cannot hide them.
    out.extend(
        unused::check_with_scope(project, sources, lint)
            .into_iter()
            .filter(|d| include(d.plugin.as_deref()))
            .chain(effective_overrides(project, include, lint))
            .chain(
                budget::check_with_scope(project, include, sources, lint)
                    .into_iter()
                    .filter(|d| include(d.plugin.as_deref())),
            ),
    );
    if strict {
        escalate_warnings(&mut out);
    }
    out
}

fn escalate_warnings(findings: &mut [Diagnostic]) {
    for diagnostic in findings {
        if diagnostic.severity == Severity::Warning && diagnostic.rule().escalates() {
            diagnostic.severity = Severity::Error;
        }
    }
}

/// Apply configured levels and report config validation findings.
pub fn apply_config(project: &Project, findings: &mut Vec<Diagnostic>) {
    config::apply(project, findings);
}

/// Profiles selected in the compiler manifest.
pub fn profiles(project: &Project) -> Vec<&'static str> {
    config::profiles(project)
}

/// Apply manifest `lint.rules` / `lint.allow` overrides to findings emitted outside [`run`]
/// (such as the CLI's build dry-run) without re-emitting lint-config validation findings.
pub fn apply_config_rules(project: &Project, findings: &mut Vec<Diagnostic>) {
    config::apply_rules_only(project, findings);
}

/// Drop each per-key advisory whose leaf an error-level guard of the same source, artifact, host
/// and plugin already names. Run it after rule configuration, which may relax a guard.
pub fn drop_guarded_advisories(findings: &mut Vec<Diagnostic>) {
    let guards: HashSet<_> = findings
        .iter()
        .filter_map(Diagnostic::guard_identity)
        .collect();
    if guards.is_empty() {
        return;
    }
    // Compute the retained positions before mutating the findings borrowed by the index.
    let keep: Vec<_> = findings
        .iter()
        .map(|finding| {
            !finding
                .advisory_identity()
                .is_some_and(|identity| guards.contains(&identity))
        })
        .collect();
    let mut keep = keep.into_iter();
    findings.retain(|_| keep.next() == Some(true));
}

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod merged_selector_tests;

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
