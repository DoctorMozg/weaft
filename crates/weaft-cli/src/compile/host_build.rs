//! What one host compile accumulates, split by who writes it, and its assembly into an output.

use super::findings::retains;
use super::finish::discard_hook_route_notices;
use super::input::CompileInput;
use super::mode::{CompileMode, HostRun};
use super::output::{CompileFailure, CompileOutput};
use super::package::package_stage;
use super::plugin_filter::PluginFilter;
use super::preselect::{PreselectScope, preselect_units};
use super::stage::companions::CompanionCx;
use super::stage::roles::{RoleReport, unrepresented_role_findings};
use super::state::{Built, Selection};
use weaft_core::diag::Diagnostic;

pub(super) struct HostBuild {
    pub(super) built: Built,
    pub(super) selection: Selection,
    pub(super) roles: RoleReport,
}

impl HostBuild {
    pub(super) fn new(mode: CompileMode, filter: &PluginFilter) -> Self {
        Self {
            built: Built::new(mode == CompileMode::Tokens),
            selection: Selection::default(),
            roles: RoleReport::new((mode == CompileMode::Lint).then_some(filter)),
        }
    }

    pub(super) fn companions<'s, 'a>(&'s mut self, run: &'s HostRun<'a>) -> CompanionCx<'s, 'a> {
        CompanionCx {
            run,
            built: &mut self.built,
            roles: &mut self.roles,
        }
    }

    /// Retain selected drop and override findings before an independent failure can stop the host.
    pub(super) fn preselect(&mut self, run: &HostRun<'_>, report_drops: bool) {
        let scope = PreselectScope {
            linting: run.mode == CompileMode::Lint,
            report_drops,
            check_guards: run.mode != CompileMode::Tokens,
        };
        let (selection, findings) = preselect_units(run.input, run.target, scope);
        self.selection = selection;
        self.built.diags.extend(findings);
    }

    /// The failure for `error`, keeping the findings retained so far.
    pub(super) fn failure(
        &mut self,
        input: &CompileInput<'_>,
        error: miette::Report,
    ) -> CompileFailure {
        self.built
            .diags
            .extend(self.built.role_guards.take(input.strict_migration));
        compile_failure(
            &mut self.built.diags,
            &mut self.selection,
            &mut self.roles,
            input.filter,
            error,
        )
    }
}

fn compile_failure(
    diags: &mut Vec<Diagnostic>,
    selection: &mut Selection,
    roles: &mut RoleReport,
    filter: &PluginFilter,
    error: miette::Report,
) -> CompileFailure {
    discard_hook_route_notices(diags);
    let diags = std::mem::take(diags)
        .into_iter()
        .filter(|d| retains(filter, d))
        .chain(roles.take())
        .collect();
    let param_errors = selection.take_errors();
    CompileFailure {
        diags,
        error,
        param_errors,
    }
}

/// The host's output; `named` skips the checks a plugin-root name error makes moot.
pub(super) fn compile_output(run: &HostRun<'_>, build: HostBuild, named: bool) -> CompileOutput {
    let HostBuild {
        mut built, roles, ..
    } = build;
    let input: &CompileInput<'_> = run.input;
    if !named {
        let unrepresented = unrepresented_role_findings(&built.emissions, input, run.host());
        built.diags.extend(unrepresented);
    }
    built
        .diags
        .extend(built.role_guards.take(input.strict_migration));

    let emits_packages = input.project.is_collection() && !named && run.mode != CompileMode::Tokens;
    if emits_packages {
        built.emissions.retain_emitted_package_paths();
    }

    let mut out = built.emissions.into_output(
        input.project.is_collection(),
        run.host(),
        built.diags,
        roles.into_vec(),
    );
    if emits_packages {
        package_stage(input, run.target, &mut out);
    }
    out
}
