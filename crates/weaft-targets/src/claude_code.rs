//! Claude Code backend.
//!
//! A thin shell since the v2 migration: the host's layout, frontmatter keys, and
//! disposition are all matrix data (`weaft_hosts::capability::CLAUDE_CODE`), so the generic
//! [`crate::target::Target::emit_artifact`] default produces the files. For reference, the matrix
//! declares: skills → `skills/<name>/SKILL.md` with `name`/`description`/`allowed-tools`
//! (hyphen)/`model` frontmatter; subagents → `agents/<name>.md` with
//! `name`/`description`/`tools`/`model`. Assets are copied by the build layer.

use crate::emitted::EmittedFile;
use crate::package::{PluginPackage, manifest_and_index};
use crate::target::Target;
use weaft_core::diag::Diagnostic;
use weaft_core::plugin::Marketplace;
use weaft_hosts::capability::{self, HostCapabilities};

pub struct ClaudeCode;

impl Target for ClaudeCode {
    fn capabilities(&self) -> &'static HostCapabilities {
        &capability::CLAUDE_CODE
    }

    fn package_files(
        &self,
        host: &HostCapabilities,
        packages: &[PluginPackage<'_>],
        marketplace: Option<&Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        manifest_and_index(host, packages, marketplace)
    }
}
