//! The per-target compile driver and the checks and stages that run around it.
//!
//! Layers, each importing only the ones above it: leaf helpers (`mode`, `site`, `findings`,
//! `locations`, `input`, `output`) → `state` → `stage` (and `preselect`, `name_findings`) →
//! `host_build` → `units` → `token_inventory` → `driver`; `finish`, `gate`, `merge` and `package`
//! sit beside the stages.

mod claims;
mod declared_files;
pub(crate) mod driver;
mod fence;
pub(crate) mod findings;
pub(crate) mod finish;
mod gate;
pub(crate) mod hook_outputs;
mod hook_publish;
mod host_build;
pub(crate) mod input;
pub(crate) mod locations;
pub(crate) mod logical_duplicates;
pub(crate) mod merge;
mod mode;
pub(crate) mod name_findings;
pub(crate) mod output;
mod package;
pub(crate) mod plugin_filter;
pub(crate) mod preselect;
mod site;
mod stage;
mod state;
pub(crate) mod token_inventory;
mod units;
pub(crate) mod unread_routes;
pub(crate) mod withhold;

use std::path::Path;
use weaft_core::ir::Project;
use weaft_core::parse;

#[cfg(test)]
mod asset_path_tests;

/// Load a project from a `--manifest-path` (file or containing directory).
pub(crate) fn load(manifest: &Path) -> miette::Result<Project> {
    let project = parse::load_project(manifest)?;
    declared_files::validate(&project)?;
    Ok(project)
}
