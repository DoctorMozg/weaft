//! What the rules can observe: a checkout on disk or the compiler's in-memory output.

use std::collections::{BTreeMap, BTreeSet};

/// Evidence available for a planned asset. Its presence is distinct from readable text.
pub struct AssetEvidence {
    pub contents: Option<String>,
    pub executable: Option<bool>,
}

/// Everything the compiler knows about one host's output before it is written.
pub(crate) struct CompiledEvidence {
    /// Every surviving file, including those whose text is unavailable.
    pub paths: BTreeSet<String>,
    /// Planned assets such as hook scripts and companion files.
    pub assets: BTreeMap<String, AssetEvidence>,
    /// Name of the marketplace the compiler emits alongside the plugin, if any.
    pub marketplace: Option<String>,
    /// Known collection siblings and their actual or statically proven package eligibility.
    pub plugins: BTreeMap<String, Option<bool>>,
}

impl CompiledEvidence {
    /// Eligibility of a local plugin; unknown siblings are unavailable once a marketplace exists.
    pub(crate) fn plugin_availability(&self, name: &str, marketplace_known: bool) -> Option<bool> {
        self.plugins
            .get(name)
            .copied()
            .unwrap_or_else(|| (marketplace_known || self.marketplace.is_some()).then_some(false))
    }
}

/// The source of truth for files, assets and plugins outside the checked inventory.
pub(crate) enum Evidence {
    /// Files read from a checkout; anything else is answered by the file system.
    Disk,
    /// Compiler output held in memory, with nothing to read on disk.
    Compiled(CompiledEvidence),
}

impl Evidence {
    pub(crate) fn compiled(&self) -> Option<&CompiledEvidence> {
        match self {
            Self::Disk => None,
            Self::Compiled(compiled) => Some(compiled),
        }
    }

    pub(crate) fn is_compiled(&self) -> bool {
        matches!(self, Self::Compiled(_))
    }

    /// The marketplace name supplied by the compiler, never present on disk.
    pub(crate) fn marketplace(&self) -> Option<&str> {
        self.compiled()?.marketplace.as_deref()
    }

    /// Whether the compiler lists `name` as a sibling plugin of the collection.
    pub(crate) fn knows_plugin(&self, name: &str) -> bool {
        self.compiled()
            .is_some_and(|compiled| compiled.plugins.contains_key(name))
    }
}

#[cfg(test)]
#[path = "evidence_tests.rs"]
mod tests;
