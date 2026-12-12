//! `--plugin NAME`: process only some plugins of a collection (ADR-0012 item 12).

use std::collections::BTreeSet;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::ir::Project;

/// The `--plugin` flag, flattened into the `Args` of build, preview, tokens and lint. It exists
/// only in `unstable-plugin-packages` builds; a default build has no such flag.
#[derive(clap::Args, Default)]
pub struct PluginArgs {
    #[cfg(feature = "unstable-plugin-packages")]
    /// Process only this plugin (repeatable).
    #[arg(long = "plugin", value_name = "NAME")]
    names: Vec<String>,
}

impl PluginArgs {
    /// The `--plugin` values; always empty in a default build.
    #[cfg_attr(
        not(feature = "unstable-plugin-packages"),
        expect(
            clippy::unused_self,
            reason = "the flag is compiled out of default builds"
        )
    )]
    pub fn names(&self) -> &[String] {
        #[cfg(feature = "unstable-plugin-packages")]
        {
            &self.names
        }
        #[cfg(not(feature = "unstable-plugin-packages"))]
        {
            &[]
        }
    }
}

/// Which plugins a command processes.
pub(crate) enum PluginFilter {
    All,
    Only(BTreeSet<String>),
}

impl PluginFilter {
    /// Validate `--plugin` names against the project. A flat project accepts only its implicit
    /// plugin name, which selects everything; an unknown name is an error listing the known ones.
    pub fn from_names(project: &Project, names: &[String]) -> miette::Result<Self> {
        let known: Vec<&str> = match &project.collection {
            Some(collection) => collection.plugins.iter().map(|p| p.name.as_str()).collect(),
            None => vec![project.implicit_plugin_name()],
        };
        if let Some(unknown) = names.iter().find(|n| !known.contains(&n.as_str())) {
            return Err(WeftError::UnknownPlugin {
                name: unknown.clone(),
                known: known.join(", "),
            }
            .into());
        }
        if names.is_empty() || !project.is_collection() {
            return Ok(Self::All);
        }
        Ok(Self::Only(names.iter().cloned().collect()))
    }

    /// Whether a unit (or a diagnostic) owned by `plugin` is processed. `None` (project-level
    /// units, merged files, gate findings) is always included.
    pub fn includes(&self, plugin: Option<&str>) -> bool {
        match self {
            Self::All => true,
            Self::Only(names) => plugin.is_none_or(|p| names.contains(p)),
        }
    }

    /// Whether a diagnostic should be kept under this filter. Untagged diagnostics (project-level,
    /// merged, gate) are always kept.
    pub fn keeps(&self, d: &Diagnostic) -> bool {
        self.includes(d.plugin.as_deref())
    }

    /// True when `--plugin` narrowed a collection to a subset of its plugins.
    pub fn is_filtered(&self) -> bool {
        matches!(self, Self::Only(_))
    }
}
