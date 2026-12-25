//! File system helpers that ignore excluded paths and redirected entries.

use crate::context::Context;
use crate::paths::path_prefix_matches;
use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Component, Path};

/// Exclusions suppress the path's inventory and diagnostic entries.
pub(super) fn excluded(ctx: &Context, relative: &str) -> bool {
    ctx.config
        .exclude
        .iter()
        .any(|pattern| path_prefix_matches(relative, pattern))
}

/// What the evidence says about one planned asset such as a hook script.
pub(super) enum AssetRead {
    Present {
        text: Option<String>,
        executable: Option<bool>,
    },
    Absent,
    /// A disk probe that failed, so absence is not proven.
    Unreadable,
}

/// Read an asset from the compiler's plan, or from the checkout without following symlinks.
pub(super) fn read_asset(ctx: &Context, relative: &str) -> AssetRead {
    if let Some(compiled) = ctx.evidence.compiled() {
        return compiled
            .assets
            .get(relative)
            .map_or(AssetRead::Absent, |asset| AssetRead::Present {
                text: asset.contents.clone(),
                executable: asset.executable,
            });
    }
    let path = Path::new(relative);
    let metadata = match plain_metadata(&ctx.root, path) {
        Ok(Some(metadata)) if metadata.is_file() => metadata,
        Ok(_) => return AssetRead::Absent,
        Err(_) => return AssetRead::Unreadable,
    };
    let text = (metadata.len() <= 1024 * 1024)
        .then(|| fs::read_to_string(ctx.root.join(path)).ok())
        .flatten();
    AssetRead::Present {
        text,
        executable: execute_mode(&metadata),
    }
}

#[cfg(unix)]
fn execute_mode(metadata: &Metadata) -> Option<bool> {
    use std::os::unix::fs::PermissionsExt as _;
    Some(metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn execute_mode(_: &Metadata) -> Option<bool> {
    None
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
