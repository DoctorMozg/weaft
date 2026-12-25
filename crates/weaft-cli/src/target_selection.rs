//! Which target backends a command compiles for.

use weaft_core::diag::WeftError;
use weaft_core::ir::Project;
use weaft_core::lint;
use weaft_hosts::capability;
use weaft_targets::Target;

pub(crate) type TargetLookup = fn(&capability::HostCapabilities) -> Option<&'static dyn Target>;

/// Pick the target backends to build: one explicit `--target`, or all project hosts.
///
/// With no explicit `--target`, an unknown id in the project's declared `supported` list is a hard
/// error — otherwise a typo (`claud-code`) would silently select zero targets and let a build /
/// preview / tokens run "succeed" having produced nothing. `lint` deliberately tolerates the same
/// typo (it reports it through the core `targets` lint) and so uses [`project_targets`] directly.
/// An artifact's own list is checked in both cases, since the typo would silently skip the artifact.
pub(crate) fn select_targets(
    project: &Project,
    explicit: Option<&str>,
    lookup: TargetLookup,
) -> miette::Result<Vec<&'static dyn Target>> {
    let targets = if let Some(id) = explicit {
        let t = project
            .info
            .targets
            .host(id)
            .and_then(lookup)
            .ok_or_else(|| WeftError::unknown_target(id))?;
        vec![t]
    } else {
        if let Some(id) = unknown_id(&project.info.targets.supported) {
            return Err(WeftError::unknown_target(id).into());
        }
        declared_targets(project, lookup)
    };
    for unit in project.units() {
        for artifact in unit.artifacts() {
            if let Some(id) = unknown_id(&artifact.frontmatter.targets.supported) {
                return Err(WeftError::unknown_artifact_target(id, artifact).into());
            }
        }
    }
    Ok(targets)
}

fn unknown_id(supported: &[String]) -> Option<&str> {
    supported
        .iter()
        .map(String::as_str)
        .find(|id| capability::by_id(id).is_none())
}

/// Lint's dry run tolerates unknown hosts, which the core `targets` lint already reports.
pub(crate) fn project_targets(project: &Project, lookup: TargetLookup) -> Vec<&'static dyn Target> {
    let mut targets = declared_targets(project, lookup);
    if project.is_collection() {
        targets.sort_unstable_by_key(|target| target.id());
        targets.dedup_by_key(|target| target.id());
    }
    targets
}

fn declared_targets(project: &Project, lookup: TargetLookup) -> Vec<&'static dyn Target> {
    lint::project_hosts(project)
        .into_iter()
        .filter_map(lookup)
        .collect()
}
