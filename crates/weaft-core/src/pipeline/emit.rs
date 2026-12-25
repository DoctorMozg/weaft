//! The pure `emit` stage — compute an artifact's output spec from the matrix layout.
//!
//! `emit` is the sixth stage of the seven-stage pipeline (parse → resolve → render → map →
//! serialize → **emit** → merge). It is a *pure* function of the resolved capability cell and
//! the already-framed body: it substitutes `{name}` into the cell's
//! [`weaft_hosts::capability::Layout::path_template`] to compute the relative output path, copies the
//! `merge` flag off the layout, and carries the framed contents through unchanged.
//!
//! It performs **no byte check** — at this stage no file has been merged yet, so the final size
//! is unknown. The hard-byte enforcement lives downstream in `weaft-cli`'s `merge_and_check`
//! (the merge stage), the only place that sees the merged bytes *and* core's budget data
//! (ADR-0005). `emit` must never hardcode a `format!`-built path; every path comes from
//! matrix data (C-CAPABILITY-MATRIX "MUST NOT hardcode file paths").
//!
//! [`EmittedSpec`]: the `{ relative_path, contents, merge }` output spec computed below.

use crate::pipeline::resolve::{Placement, Resolved};
use crate::plugin::package_root;
use std::path::PathBuf;

/// The output spec for one artifact: where it lands, what it contains, and whether it merges.
///
/// Produced by [`emit`] purely from the resolved capability cell's
/// [`weaft_hosts::capability::Layout`] and the already-framed body. The downstream merge stage
/// (`weaft-cli`'s `merge_and_check`) concatenates specs whose `merge` is `true` and that share a
/// `relative_path`, and applies the hard-byte budget to the final merged bytes.
#[derive(Debug, Clone)]
pub struct EmittedSpec {
    /// Path relative to the target's output root, templated from the cell's layout.
    pub relative_path: PathBuf,
    /// The framed body, carried through from the serialize stage unchanged.
    pub contents: String,
    /// Whether artifacts sharing this path merge into one file (e.g. `AGENTS.md` sections).
    pub merge: bool,
    /// The plugin that owns this spec in a collection; `None` for flat and project-level files.
    pub plugin: Option<String>,
}

/// Compute an artifact's emitted path relative to the target's output root (`dist/<host>/`).
///
/// For `Placement::Package` the layout template is rooted under `plugins/<plugin>/` via
/// [`package_root`]; all other placements use the layout template directly.
#[must_use]
pub fn output_path(resolved: &Resolved<'_>, name: &str) -> PathBuf {
    let rel = PathBuf::from(resolved.layout.path_template.replace("{name}", name));
    match (resolved.placement, resolved.plugin) {
        (Placement::Package, Some(plugin)) => package_root(plugin).join(rel),
        _ => rel,
    }
}

/// The pure `emit` stage: compute an artifact's [`EmittedSpec`] from its resolved cell.
///
/// The relative path comes *only* from [`output_path`] — never a hardcoded `format!`
/// (C-CAPABILITY-MATRIX). The `merge` flag is copied off the layout, `plugin` comes from
/// `resolved.plugin`, and the `framed` body is carried through unchanged. This function is pure:
/// no I/O and no byte check (no file has been merged yet, so the final size is unknown — that
/// enforcement lives downstream in `weaft-cli`'s `merge_and_check`).
#[must_use]
pub fn emit(resolved: &Resolved<'_>, name: &str, framed: String) -> EmittedSpec {
    EmittedSpec {
        relative_path: output_path(resolved, name),
        contents: framed,
        merge: resolved.layout.merge,
        plugin: resolved.plugin.map(str::to_owned),
    }
}

#[cfg(test)]
#[path = "emit_tests.rs"]
mod tests;
