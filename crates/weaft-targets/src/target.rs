//! The [`Target`] trait: one backend per host.

use crate::emitted::EmittedFile;
use crate::package::PluginPackage;
use crate::serialize;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::ir::Artifact;
use weaft_core::ir::Marketplace;
use weaft_core::pipeline::emit::emit;
use weaft_core::pipeline::map::{FieldTransformSet, MappedFields, NoTransforms};
use weaft_core::pipeline::overrides::OverrideView;
use weaft_core::pipeline::resolve::Resolved;
use weaft_hosts::capability::HostCapabilities;

/// The shared no-op transform set returned by [`Target::field_transforms`]'s default. Most
/// hosts need no value surgery, so they all borrow this one static (ADR-0002 point 1).
static NO_TRANSFORMS: NoTransforms = NoTransforms;

/// A compilation target / host backend.
///
/// A backend is intentionally thin: it names the host through [`Target::capabilities`].
/// Everything format-specific — layout, frontmatter keys, disposition — is driven by the
/// matrix and the pure pipeline stages (resolve → map → serialize → emit). Backends can
/// validate authored values and adapt host-specific framing.
pub trait Target {
    fn capabilities(&self) -> &'static HostCapabilities;

    /// The host id; the registry joins backends to the capability matrix through it.
    fn id(&self) -> &'static str {
        self.capabilities().id
    }

    /// Reject declarations the selected host cannot represent before rendering. `view` is the
    /// artifact's validated, selected `targets.<host>` block with its authored leaves.
    fn validate_artifact(
        &self,
        _artifact: &Artifact,
        _view: &OverrideView,
    ) -> Result<(), WeftError> {
        Ok(())
    }

    /// Compile-owned errors that withhold `artifact` on this host, collected for every selected
    /// artifact before any render (ADR-0029, ADR-0035). The caller adds the plugin and source.
    fn preflight(&self, _artifact: &Artifact, _view: &OverrideView) -> Vec<Diagnostic> {
        Vec::new()
    }

    /// The host's field-value transform set (ADR-0002's first seam). The default is a shared
    /// no-op: a field flagged `transform: true` in the matrix flows through the generic map
    /// unchanged unless the backend adapts its value.
    fn field_transforms(&self) -> &'static dyn FieldTransformSet {
        &NO_TRANSFORMS
    }

    /// Frame mapped fields and a rendered body for the host's reader.
    fn frame_artifact(&self, resolved: &Resolved<'_>, fields: MappedFields, body: &str) -> String {
        frame_mapped_artifact(resolved, &fields, body)
    }

    /// Emit one resolved artifact into an [`EmittedFile`] from its already-framed body.
    ///
    /// The default delegates to the pure [`emit`] stage — the relative path comes purely
    /// from the resolved cell's layout template (`{name}` substituted), and the `merge` flag
    /// becomes [`EmittedFile::concatenate`]. The framed body is carried through unchanged. A
    /// host whose framing needs a final adjustment (agents-md trims its `PlainMarkdown`
    /// sections) overrides this.
    fn emit_artifact(&self, resolved: &Resolved<'_>, name: &str, framed: String) -> EmittedFile {
        let spec = emit(resolved, name, framed);
        EmittedFile {
            relative_path: spec.relative_path,
            contents: spec.contents.into_bytes(),
            concatenate: spec.merge,
            plugin: spec.plugin,
        }
    }

    /// Emit host-specific plugin package manifests and marketplace index files (ADR-0013).
    /// Use the selected host view that resolved the package contents. The default emits nothing.
    fn package_files(
        &self,
        _host: &HostCapabilities,
        _packages: &[PluginPackage<'_>],
        _marketplace: Option<&Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        Ok(Vec::new())
    }
}

pub(crate) fn frame_mapped_artifact(
    resolved: &Resolved<'_>,
    fields: &MappedFields,
    body: &str,
) -> String {
    let format = if resolved.is_reference_file() {
        weaft_hosts::serfmt::SerFormat::PlainMarkdown
    } else {
        resolved.cell.format
    };
    serialize::frame(format, fields, body)
}

#[cfg(test)]
#[path = "target_tests.rs"]
mod tests;
