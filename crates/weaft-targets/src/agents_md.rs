//! Generic AGENTS.md backend.
//!
//! Layout and disposition come from `weaft_hosts::capability::AGENTS_MD`: skills and instructions
//! fold into one root `AGENTS.md` of plain-Markdown sections, and subagents resolve `Drop`.
//!
//! `emit_artifact` is overridden to trim each section's trailing whitespace and end it with one
//! newline. The `PlainMarkdown` serializer is verbatim by contract, so the trim cannot live in the
//! shared framing; the `hello` agents-md snapshot pins these bytes.

use crate::emitted::EmittedFile;
use crate::target::Target;
use weaft_core::pipeline::emit::emit;
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::serfmt::SerFormat;

pub struct AgentsMd;

impl Target for AgentsMd {
    fn capabilities(&self) -> &'static HostCapabilities {
        &capability::AGENTS_MD
    }

    fn emit_artifact(
        &self,
        resolved: &weaft_core::pipeline::resolve::Resolved<'_>,
        name: &str,
        framed: String,
    ) -> EmittedFile {
        let spec = emit(resolved, name, framed);
        // Confined to PlainMarkdown so a frontmatter-bearing agents-md cell is never trimmed.
        let contents = if resolved.cell.format == SerFormat::PlainMarkdown {
            format!("{}\n", spec.contents.trim_end())
        } else {
            spec.contents
        };
        EmittedFile {
            relative_path: spec.relative_path,
            contents: contents.into_bytes(),
            concatenate: spec.merge,
            plugin: spec.plugin,
        }
    }
}
