//! Findings about roles a beneficiary reaches in another plugin.

use crate::compile::findings::{dependency_role_findings, for_beneficiary};
use crate::compile::plugin_filter::PluginFilter;
use crate::compile::state::{LintState, RoleFindings, TokenState};
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Artifact, Project, Unit};
use weaft_core::render::{RoleIdentity, RoleLookup};
use weaft_hosts::capability::HostCapabilities;

/// The role findings of a compile, and the lint bookkeeping that keeps each pair to one report.
pub(in crate::compile) struct RoleReport {
    findings: RoleFindings,
    lint: Option<LintState>,
}

impl RoleReport {
    /// `lint_filter` is set when the compile lints, so reached roles get their field findings.
    pub(in crate::compile) fn new(lint_filter: Option<&PluginFilter>) -> Self {
        Self {
            findings: RoleFindings::default(),
            lint: lint_filter.map(LintState::new),
        }
    }

    pub(in crate::compile) fn take(&mut self) -> Vec<Diagnostic> {
        self.findings.take()
    }

    pub(in crate::compile) fn into_vec(self) -> Vec<Diagnostic> {
        self.findings.into_vec()
    }

    pub(in crate::compile) fn collect(
        &mut self,
        tokens: Option<&mut TokenState>,
        beneficiary: Unit<'_>,
        host: &HostCapabilities,
        lookup: &RoleLookup<'_>,
    ) {
        self.findings.record_new(dependency_role_findings(lookup));
        let Some(name) = beneficiary.plugin_name() else {
            return;
        };
        let reached = || {
            lookup
                .attempted()
                .into_iter()
                .filter(|role| role.owner != Some(name))
        };
        if let Some(tokens) = tokens {
            if reached().next().is_some() {
                tokens.mark_relevant(name);
            }
        }
        if let Some(lint) = &mut self.lint {
            for role in reached() {
                if lint.first_check(name, role.source_path) {
                    let findings = reached_role_findings(beneficiary, role, host, lint);
                    self.findings
                        .extend(findings.into_iter().map(|d| for_beneficiary(d, Some(name))));
                }
            }
        }
    }
}

/// The field findings of a reached role, plus its required fields when core lint skipped it.
fn reached_role_findings(
    beneficiary: Unit<'_>,
    role: RoleIdentity<'_>,
    host: &HostCapabilities,
    lint: &LintState,
) -> Vec<Diagnostic> {
    let (unit, artifact) = role_source(beneficiary.project, role);
    let mut findings = weaft_core::lint::reached_role_field_findings(unit, artifact, host);
    // Core lint already checks required fields on selected sources.
    if lint.is_unselected(unit.plugin_name()) {
        let mut required = Vec::new();
        weaft_core::lint::required::check_prose(artifact, &mut required);
        findings.extend(required.into_iter().map(|d| {
            d.with_host(host.id)
                .with_plugin(unit.plugin_name())
                .with_project_source(&artifact.source_path, &unit.project.root)
        }));
    }
    findings
}

pub(in crate::compile) fn role_source<'a>(
    project: &'a Project,
    role: RoleIdentity<'_>,
) -> (Unit<'a>, &'a Artifact) {
    let unit = project
        .units()
        .into_iter()
        .find(|unit| unit.plugin_name() == role.owner)
        .expect("role owner belongs to the project");
    let artifact = unit
        .agents()
        .find(|artifact| artifact.source_path == role.source_path)
        .expect("role comes from its owner's subagents");
    (unit, artifact)
}
