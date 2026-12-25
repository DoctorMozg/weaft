//! File system helpers that ignore excluded paths and redirected entries.

use crate::context::Context;
use crate::paths::path_prefix_matches;
use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Component, Path};

pub(super) fn excluded(ctx: &Context, relative: &str) -> bool {
    ctx.config
        .exclude
        .iter()
        .any(|pattern| path_prefix_matches(relative, pattern))
}

/// Reject redirected parents and leaves before reading any target metadata.
pub(super) fn plain_metadata(root: &Path, relative: &Path) -> io::Result<Option<Metadata>> {
    let mut path = root.to_path_buf();
    let mut result = fs::symlink_metadata(&path)?;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "path is not root relative",
            ));
        };
        if redirected(&result) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "path passes through a symlink",
            ));
        }
        path.push(name);
        match fs::symlink_metadata(&path) {
            Ok(metadata) => result = metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
    }
    if redirected(&result) {
        return Err(io::Error::new(ErrorKind::InvalidInput, "path is a symlink"));
    }
    Ok(Some(result))
}

fn redirected(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        metadata.is_symlink() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_symlink()
    }
}
