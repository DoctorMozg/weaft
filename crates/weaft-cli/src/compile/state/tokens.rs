//! What the `tokens` compile tracks beyond a build: which packages matter and what blocks them.

use crate::compile::output::RoleGates;
use std::collections::{BTreeMap, BTreeSet};
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::render::DependencyParameterError;

#[derive(Default)]
pub(crate) struct TokenState {
    parameter_errors: BTreeMap<usize, miette::Report>,
    relevance: BTreeSet<String>,
    gates: RoleGates,
    hook_errors: Vec<Diagnostic>,
}

impl TokenState {
    pub(crate) fn mark_relevant(&mut self, plugin: &str) {
        self.relevance.insert(plugin.to_owned());
    }

    pub(crate) fn is_relevant(&self, plugin: &str) -> bool {
        self.relevance.contains(plugin)
    }

    pub(crate) fn block_package(&mut self, plugin: &str) {
        self.gates.block_package(plugin);
    }

    /// Keep the first failure of a unit; later ones describe the same cause.
    pub(crate) fn record_parameter_error(
        &mut self,
        unit: usize,
        error: impl FnOnce() -> miette::Report,
    ) {
        self.parameter_errors.entry(unit).or_insert_with(error);
    }

    pub(crate) fn extend_hook_errors(&mut self, errors: impl IntoIterator<Item = Diagnostic>) {
        self.hook_errors.extend(errors);
    }

    pub(crate) fn has_hook_errors(&self) -> bool {
        !self.hook_errors.is_empty()
    }

    pub(crate) fn clear_hook_errors(&mut self) {
        self.hook_errors.clear();
    }

    pub(crate) fn take_hook_errors(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.hook_errors)
    }

    /// A relevant package blocks on hook errors; they report only then.
    pub(crate) fn admit_hook_errors(&mut self, plugin: &str) -> Vec<Diagnostic> {
        let errors = self.take_hook_errors();
        if self.is_relevant(plugin) && !errors.is_empty() {
            self.block_package(plugin);
            return errors;
        }
        Vec::new()
    }

    /// Keep the relevant plugins that publish something, and hand over the gates and failures.
    pub(crate) fn finish(
        self,
        publishes: impl Fn(&str) -> bool,
    ) -> (BTreeSet<String>, RoleGates, BTreeMap<usize, miette::Report>) {
        let mut relevant = self.relevance;
        relevant.retain(|name| publishes(name));
        (relevant, self.gates, self.parameter_errors)
    }
}

/// Whether `error` is a dependency's parameter failure. Only the `tokens` compile keeps it; every
/// compile treats the render as handled.
pub(crate) fn retain_dependency_parameter_error(
    tokens: Option<&mut TokenState>,
    error: &WeftError,
) -> bool {
    let Some(cause) = DependencyParameterError::from_render(error) else {
        return false;
    };
    if let Some(tokens) = tokens {
        tokens.record_parameter_error(cause.owner, || {
            miette::Report::from(cause.diagnostic())
                .wrap_err(format!("[{}] {}", cause.plugin, cause.host))
        });
    }
    true
}
