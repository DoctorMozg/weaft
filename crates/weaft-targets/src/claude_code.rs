//! Claude Code backend.
//!
//! A thin shell since the v2 migration: the host's layout, frontmatter keys, and
//! disposition are all matrix data (`weaft_hosts::capability::CLAUDE_CODE`), so the generic
//! [`crate::Target::emit_artifact`] default produces the files. For reference, the matrix
//! declares: skills → `skills/<name>/SKILL.md` with `name`/`description`/`allowed-tools`
//! (hyphen)/`model` frontmatter; subagents → `agents/<name>.md` with
//! `name`/`description`/`tools`/`model`. Assets are copied by the build layer.

use crate::package::{ManifestRules, SourceStyle, manifest_and_index};
use crate::{EmittedFile, PluginPackage, Target};
use weaft_core::diag::Diagnostic;
use weaft_core::plugin::Marketplace;
use weaft_hosts::capability::{self, HostCapabilities};

const MANIFEST_RULES: ManifestRules = ManifestRules {
    required: &[],
    author_url: true,
    dependencies: true,
    source: SourceStyle::RelativePath,
};

pub struct ClaudeCode;

impl Target for ClaudeCode {
    fn id(&self) -> &'static str {
        "claude-code"
    }

    fn capabilities(&self) -> &'static HostCapabilities {
        &capability::CLAUDE_CODE
    }

    fn package_files(
        &self,
        packages: &[PluginPackage<'_>],
        marketplace: Option<&Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        manifest_and_index(self.capabilities(), &MANIFEST_RULES, packages, marketplace)
    }
}
