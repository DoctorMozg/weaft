//! The `emit` stage: an artifact's relative output path and merge flag from the matrix layout.
//!
//! It does no byte check, since no file has been merged yet and the final size is unknown. Hard
//! byte caps are enforced in `weaft-cli`'s `compile/finish.rs`, which sees the final bytes and
//! core's budget data (ADR-0005). Every path comes from matrix data (C-CAPABILITY-MATRIX).

use crate::ir::package_root;
use crate::pipeline::resolve::{Placement, Resolved};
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

/// Compute an artifact's [`EmittedSpec`] from its resolved cell, carrying the framed body through.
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
