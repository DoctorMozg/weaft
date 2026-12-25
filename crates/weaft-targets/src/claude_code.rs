//! Claude Code backend.
//!
//! Layout, frontmatter keys and disposition are matrix data
//! (`weaft_hosts::capability::CLAUDE_CODE`), so the generic
//! [`crate::target::Target::emit_artifact`] default produces the files. The build layer copies
//! assets.

use crate::emitted::EmittedFile;
use crate::package::{PluginPackage, manifest_and_index};
use crate::target::Target;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Marketplace;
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
