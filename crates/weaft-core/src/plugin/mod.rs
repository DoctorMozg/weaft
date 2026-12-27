//! Plugin collections built as per-host packages (ADR-0012 as amended by ADR-0013).

pub mod declared_files;
pub mod diags;
pub mod discover;
pub mod files;
mod literal_markdown;
mod merge;

pub use discover::{is_kebab_name, validate_plugin_name};
