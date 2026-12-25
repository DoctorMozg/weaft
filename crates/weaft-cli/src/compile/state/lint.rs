//! What the `lint` compile tracks beyond a build: the plugin filter and role fields already checked.

use crate::compile::plugin_filter::PluginFilter;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(crate) struct LintState<'a> {
    filter: &'a PluginFilter,
    checked_role_fields: BTreeSet<(String, PathBuf)>,
}

impl<'a> LintState<'a> {
    pub(crate) fn new(filter: &'a PluginFilter) -> Self {
        Self {
            filter,
            checked_role_fields: BTreeSet::new(),
        }
    }

    /// True the first time `beneficiary` reaches the role at `source`, so each pair reports once.
    pub(crate) fn first_check(&mut self, beneficiary: &str, source: &Path) -> bool {
        self.checked_role_fields
            .insert((beneficiary.to_owned(), source.to_owned()))
    }

    /// Whether `plugin` is outside the filter, so core lint has not checked its required fields.
    pub(crate) fn is_unselected(&self, plugin: Option<&str>) -> bool {
        !self.filter.includes(plugin)
    }
}
