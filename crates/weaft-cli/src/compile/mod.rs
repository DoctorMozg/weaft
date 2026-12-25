//! The per-target compile driver and the checks and stages that run around it.

mod claims;
mod fence;
pub(crate) mod findings;
mod gate;
pub(crate) mod hook_outputs;
mod hook_publish;
pub(crate) mod input;
pub(crate) mod logical_duplicates;
pub(crate) mod merge;
pub(crate) mod output;
mod package;
pub(crate) mod pipeline;
pub(crate) mod plugin_filter;
mod state;
pub(crate) mod unread_routes;
pub(crate) mod withhold;

use std::path::Path;
use weaft_core::ir::Project;
use weaft_core::parse;

#[cfg(test)]
mod asset_path_tests;

/// Load a project from a `--manifest-path` (file or containing directory).
pub(crate) fn load(manifest: &Path) -> miette::Result<Project> {
    Ok(parse::load_project(manifest)?)
}
