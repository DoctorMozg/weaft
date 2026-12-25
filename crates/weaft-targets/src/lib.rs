//! Target backends: thin shells that name a host and carry its capability matrix.
//!
//! The per-host facts — file layout, frontmatter key casing, drop/fold disposition,
//! serialization format — live in the capability matrix ([`weaft_hosts::capability`]) and
//! the pure pipeline stages, not in the backends. A backend declares only its
//! [`Target::capabilities`]; the generic [`Target::emit_artifact`] default turns a resolved
//! cell and framed body into an [`EmittedFile`] via the matrix layout. One seam stays open
//! for the rare host that needs it (ADR-0002): [`Target::field_transforms`], which codex uses
//! for its TOML body field.
//!
//! Emitted file paths are relative to `dist/<target-id>/`. When two emitted files share a
//! relative path (e.g. every skill maps to a single `AGENTS.md`), the build layer
//! concatenates them — see [`EmittedFile::concatenate`].

pub mod agents_md;
pub mod antigravity;
pub mod claude_code;
pub mod codex;
pub mod cursor;
mod emitted;
pub mod hooks;
pub mod opencode;
pub mod opencode_plugin;
pub mod package;
pub mod pi;
pub mod portable_hooks;
mod registry;
mod restrictions;
pub mod serialize;
mod target;

pub use emitted::{ArtifactEmission, EmittedFile};
pub use package::{InlineArtifact, PluginPackage};
pub use registry::{all_targets, target_by_id, target_for_host};
pub use target::Target;
