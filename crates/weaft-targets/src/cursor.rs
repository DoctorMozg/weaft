//! Cursor backend.
//!
//! Layout, frontmatter keys and disposition are matrix data (`weaft_hosts::capability::CURSOR`),
//! so the generic [`crate::target::Target::emit_artifact`] default produces the files. Cursor
//! cannot bundle skill assets (`supports_assets`); lint warns when an inlined skill has some.

use crate::emitted::EmittedFile;
use crate::package::{PluginPackage, manifest_and_index};
use crate::target::Target;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Marketplace;
use weaft_hosts::capability::{self, HostCapabilities};

pub struct Cursor;

impl Target for Cursor {
    fn capabilities(&self) -> &'static HostCapabilities {
        &capability::CURSOR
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
