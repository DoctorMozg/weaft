//! Cursor backend.
//!
//! A thin shell since the v2 migration: the host's layout, frontmatter keys, and
//! disposition are all matrix data (`weaft_hosts::capability::CURSOR`), so the generic
//! [`crate::Target::emit_artifact`] default produces the files. For reference, the matrix
//! declares: skills → `rules/<name>.mdc` with `description`/`globs`/`alwaysApply`
//! (camelCase, no `name`); subagents → `agents/<name>.md` with
//! `name`/`description`/`model`/`readonly`/`is_background`. Assets are not supported; the
//! build/lint layer warns when assets are present.

use crate::package::{ManifestRules, SourceStyle, manifest_and_index};
use crate::{EmittedFile, PluginPackage, Target};
use weaft_core::diag::Diagnostic;
use weaft_core::plugin::Marketplace;
use weaft_hosts::capability::{self, HostCapabilities};

const MANIFEST_RULES: ManifestRules = ManifestRules {
    required: &[],
    author_url: false,
    dependencies: false,
    source: SourceStyle::RelativePath,
};

pub struct Cursor;

impl Target for Cursor {
    fn id(&self) -> &'static str {
        "cursor"
    }

    fn capabilities(&self) -> &'static HostCapabilities {
        &capability::CURSOR
    }

    fn package_files(
        &self,
        packages: &[PluginPackage<'_>],
        marketplace: Option<&Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        manifest_and_index(self.capabilities(), &MANIFEST_RULES, packages, marketplace)
    }
}
