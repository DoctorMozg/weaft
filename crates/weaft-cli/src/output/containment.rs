//! Stale and unsafe destination checks and link-free writes for directory builds of hosts that
//! carry hooks (ADR-0027 determination 12).

use super::check_relative;
use crate::paths::filesystem_member_path;
use miette::{IntoDiagnostic, WrapErr};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_hosts::rules;

/// Walk `relative` under the trusted `out` root without following links: every existing parent
/// must be a real directory and an existing leaf a regular file.
pub(crate) fn inspect(
    out: &Path,
    relative: &Path,
    host: &str,
) -> miette::Result<Option<Diagnostic>> {
    Ok(match file_status(out, relative)? {
        FileStatus::Unsafe(path, reason) => Some(unsafe_destination(host, &path, reason)),
        FileStatus::Missing | FileStatus::Present => None,
    })
}

enum FileStatus {
    Missing,
    Present,
    Unsafe(PathBuf, &'static str),
}

fn file_status(out: &Path, relative: &Path) -> miette::Result<FileStatus> {
    let mut path = out.to_path_buf();
    let mut shown = PathBuf::new();
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        path.push(component);
        shown.push(component);
        let Some(kind) = lstat(&path)? else {
            return Ok(FileStatus::Missing);
        };
        let leaf = components.peek().is_none();
        let reason = if kind.is_symlink() {
            "is linked, so writing through it could change files outside this host's planned output"
        } else if leaf && !kind.is_file() {
            "is non-regular (not a plain file), so it cannot be replaced safely"
        } else if !leaf && !kind.is_dir() {
            "is non-regular: a directory is expected there"
        } else {
            continue;
        };
        return Ok(FileStatus::Unsafe(shown, reason));
    }
    Ok(FileStatus::Present)
}

fn unsafe_destination(host: &str, shown: &Path, reason: &str) -> Diagnostic {
    let shown = filesystem_member_path(shown);
    Diagnostic::error(
        &rules::WLH008,
        format!("{host}: output withheld: `{shown}` {reason}"),
    )
    .with_host(host)
    .with_help("replace it with a plain file or directory, or build into a fresh `--out`")
}

pub(crate) fn lstat(path: &Path) -> miette::Result<Option<std::fs::FileType>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta.file_type())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error)
            .into_diagnostic()
            .wrap_err_with(|| format!("inspecting output destination {}", path.display())),
    }
}

pub(crate) fn file_exists(out: &Path, relative: &Path) -> miette::Result<bool> {
    match file_status(out, relative)? {
        FileStatus::Present => Ok(true),
        FileStatus::Missing => Ok(false),
        FileStatus::Unsafe(path, reason) => {
            miette::bail!("`{}` {reason}", filesystem_member_path(&path))
        },
    }
}

/// Create `relative` under `root` one component at a time, refusing any existing component that
/// is not a real directory (`create_dir_all` would follow a linked one).
pub(crate) fn create_dirs(root: &Path, relative: &Path) -> miette::Result<()> {
    // The root is the invocation's own `--out` (or a host directory already verified under it).
    std::fs::create_dir_all(root)
        .into_diagnostic()
        .wrap_err_with(|| format!("creating {}", root.display()))?;
    let mut path = root.to_path_buf();
    for component in relative.components() {
        path.push(component);
        match std::fs::create_dir(&path) {
            Ok(()) => continue,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {},
            Err(error) => {
                return Err(error)
                    .into_diagnostic()
                    .wrap_err_with(|| format!("creating {}", path.display()));
            },
        }
        let real_dir = lstat(&path)?.is_some_and(|kind| kind.is_dir() && !kind.is_symlink());
        if !real_dir {
            return Err(miette::miette!(
                "refusing to write under {}: it is no longer a real directory",
                path.display()
            ));
        }
    }
    Ok(())
}

/// Write `contents` to `root/relative` through a fresh temporary file in the verified parent,
/// renamed over the leaf so an existing link is replaced, never followed.
pub(crate) fn write(
    root: &Path,
    relative: &Path,
    contents: &[u8],
    mode: u32,
) -> miette::Result<()> {
    check_relative(relative)?;
    // shortcut: parents are re-verified by path, not held open; move to openat-style no-follow
    // opens if builds must withstand a concurrent process swapping output directories.
    let parent = relative.parent().unwrap_or_else(|| Path::new(""));
    create_dirs(root, parent)?;
    let dir = root.join(parent);
    let path = root.join(relative);
    let mut staged = tempfile::NamedTempFile::new_in(&dir)
        .into_diagnostic()
        .wrap_err_with(|| format!("staging {}", path.display()))?;
    staged
        .write_all(contents)
        .into_diagnostic()
        .wrap_err_with(|| format!("staging {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        staged
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(mode))
            .into_diagnostic()
            .wrap_err_with(|| format!("setting mode {mode:o} on {}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    staged
        .persist(&path)
        .into_diagnostic()
        .wrap_err_with(|| format!("publishing {}", path.display()))?;
    Ok(())
}
