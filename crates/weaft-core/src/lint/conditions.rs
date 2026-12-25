//! Artifact `when` conditions evaluated once per lint run, and the scope that hands the result to
//! the passes.

use super::hosts::{HostView, artifact_hosts, merged_contributor};
use crate::diag::{Diagnostic, WeftError, project_relative};
use crate::ir::{Artifact, Project};
use crate::params;
use crate::pipeline::resolve::{Scope, resolve};
use crate::render::lint_artifact_enabled_for;
use std::collections::HashSet;
use std::path::Path;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules::WLT001;

#[derive(Default)]
pub(super) struct Conditions<'a> {
    disabled: HashSet<(&'a Path, &'static str)>,
    pub(super) errors: Vec<Diagnostic>,
    /// The `--param` overrides of the linted environment.
    pub(super) overrides: &'a [(String, String)],
}

/// What a pass sees of the lint environment: the compiler's view of each host and the conditions
/// evaluated against it.
#[derive(Clone, Copy)]
pub(super) struct LintScope<'a> {
    pub(super) host_view: HostView<'a>,
    pub(super) conditions: &'a Conditions<'a>,
}

impl LintScope<'_> {
    pub(super) fn host(&self, host: &'static HostCapabilities) -> &'static HostCapabilities {
        (self.host_view)(host)
    }

    pub(super) fn includes(&self, artifact: &Artifact, host: &HostCapabilities) -> bool {
        self.conditions.includes(artifact, host)
    }
}

impl<'a> Conditions<'a> {
    pub(super) fn evaluate(
        project: &'a Project,
        host_view: HostView<'_>,
        include: &dyn Fn(Option<&str>) -> bool,
    ) -> Self {
        Self::evaluate_with_params(project, host_view, include, &[])
    }

    /// A condition that reads a parameter whose override failed is skipped without a finding;
    /// the parameter error itself is reported once by the budget pass.
    pub(super) fn evaluate_with_params(
        project: &'a Project,
        host_view: HostView<'_>,
        include: &dyn Fn(Option<&str>) -> bool,
        overrides: &'a [(String, String)],
    ) -> Self {
        let mut conditions = Self {
            overrides,
            ..Self::default()
        };
        for unit in project.units() {
            let values = params::resolve_for_selection(&unit.info().parameters, overrides);
            let scope = Scope::for_unit(unit);
            for artifact in unit.artifacts() {
                if artifact.frontmatter.when.is_none() {
                    continue;
                }
                for host in artifact_hosts(unit, &artifact.frontmatter.targets)
                    .into_iter()
                    .map(host_view)
                {
                    match lint_artifact_enabled_for(artifact, host, &values) {
                        Ok(Some(true)) => continue,
                        Ok(Some(false) | None) => {},
                        Err(error) => {
                            if include(unit.plugin_name())
                                || merged_contributor(unit, &resolve(artifact, host, scope))
                            {
                                let message = match &error {
                                    WeftError::Render { source, .. } => {
                                        format!("{error}: {source}")
                                    },
                                    _ => error.to_string(),
                                };
                                conditions.errors.push(
                                    Diagnostic::error(&WLT001, message)
                                        .with_host(host.id)
                                        .with_plugin(unit.plugin_name())
                                        .with_location(project_relative(
                                            &artifact.source_path,
                                            &project.root,
                                        )),
                                );
                            }
                        },
                    }
                    conditions.disabled.insert((&artifact.source_path, host.id));
                }
            }
        }
        conditions
    }

    pub(super) fn includes(&self, artifact: &Artifact, host: &HostCapabilities) -> bool {
        !self
            .disabled
            .contains(&(artifact.source_path.as_path(), host.id))
    }
}
