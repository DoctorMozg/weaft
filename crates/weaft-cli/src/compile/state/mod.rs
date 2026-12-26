//! The state one host compile accumulates, split by who owns each piece.

mod built;
mod emissions;
mod lint;
mod role_findings;
mod role_guards;
mod selection;
mod tokens;

pub(super) use built::Built;
pub(super) use emissions::Emissions;
pub(super) use lint::LintState;
pub(super) use role_findings::RoleFindings;
pub(super) use role_guards::RoleGuards;
pub(super) use selection::Selection;
pub(super) use tokens::{TokenState, retain_dependency_parameter_error};

#[cfg(test)]
mod emissions_tests;
#[cfg(test)]
mod lint_tests;
#[cfg(test)]
mod role_findings_tests;
#[cfg(test)]
mod selection_tests;
#[cfg(test)]
mod tokens_tests;
