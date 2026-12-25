//! Filesystem helpers: asset discovery, companion walks and path handling.

mod assets;
mod companion_walk;
mod paths;

pub use assets::{Asset, list_assets, list_assets_strict, read_bytes};
pub use companion_walk::CompanionFile;
pub(crate) use companion_walk::{
    CompanionWalk, NESTED_SKILL_ERROR, companion_files, walk_companions,
};
pub(crate) use paths::{
    check_contained_path, entries, has_hidden_component, is_file, normalize_root, project_relative,
    read, relative_display, safe_join, subdirectories,
};
