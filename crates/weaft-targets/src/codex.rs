//! Codex backend.
//!
//! Layout and frontmatter come from `weaft_hosts::capability::CODEX`. Skills use the Agent Skills
//! tree `.agents/skills/`, not codex's own `.codex/`; project subagents are TOML in
//! `.codex/agents/`, packaged ones are Markdown in `roles/`.
//!
//! [`CodexTransforms`] uses ADR-0002's transform seam to drop the `developer_instructions` carrier
//! field so `TomlDocument::frame` injects the rendered body. The map stage only sees the
//! un-rendered `artifact.body`, so only `frame` can supply it.

use crate::emitted::EmittedFile;
use crate::package::mcp;
use crate::package::{PluginPackage, manifest_and_index};
use crate::target::Target;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Artifact, Marketplace};
use weaft_core::pipeline::map::{FieldContext, FieldTransformSet, MappedFields};
use weaft_core::pipeline::{overrides::OverrideView, resolve::Resolved};
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::Value;

/// The codex subagent body-carrier field. Kept in sync with
/// `weaft_targets::serialize::toml_json`'s `TOML_BODY_CARRIER` and the codex subagent field-map:
/// the transform suppresses this field so the serializer injects the rendered body under it.
const DEVELOPER_INSTRUCTIONS: &str = "developer_instructions";

pub struct Codex;

impl Target for Codex {
    fn capabilities(&self) -> &'static HostCapabilities {
        &capability::CODEX
    }

    fn field_transforms(&self) -> &'static dyn FieldTransformSet {
        &CODEX_TRANSFORMS
    }

    fn preflight(&self, artifact: &Artifact, _view: &OverrideView) -> Vec<Diagnostic> {
        if artifact.kind == ArtifactKind::McpServer {
            return mcp::preflight(artifact);
        }
        Vec::new()
    }

    fn frame_artifact(
        &self,
        resolved: &Resolved<'_>,
        mut fields: MappedFields,
        body: &str,
    ) -> String {
        if resolved.effective_kind == ArtifactKind::McpServer {
            mcp::remove_transport_type(&mut fields);
        }
        let format = if resolved.is_reference_file() {
            weaft_hosts::serfmt::SerFormat::PlainMarkdown
        } else {
            resolved.cell.format
        };
        crate::serialize::frame(format, &fields, body)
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

/// The shared codex transform set. Stateless, so a single static is borrowed by every emit.
static CODEX_TRANSFORMS: CodexTransforms = CodexTransforms;

/// Codex's field-value transform set (ADR-0002's first seam).
///
/// The only field codex flags `transform: true` is `developer_instructions`, the TOML
/// body-carrier. The transform drops it (returns `None`) so the body never comes from a stray
/// top-level frontmatter field; the rendered body is injected downstream by the TOML serializer
/// instead (see this module's docs). Every other field is `transform: false` and never reaches
/// this hook, so they flow through the generic map unchanged.
pub struct CodexTransforms;

impl FieldTransformSet for CodexTransforms {
    fn transform(&self, ctx: &FieldContext<'_>, current: Option<Value>) -> Option<Value> {
        if ctx.field == DEVELOPER_INSTRUCTIONS {
            // Suppress the carrier field so `serialize::frame` injects the *rendered* body under
            // it (the only stage that sees the rendered body). A stray frontmatter value would
            // otherwise win over the rendered body and leak stale text.
            None
        } else {
            current
        }
    }
}
