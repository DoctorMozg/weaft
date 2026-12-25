//! Everything the CLI writes to disk: plain files, link-free host trees and archives.

pub(crate) mod archive;
pub(crate) mod containment;

use miette::IntoDiagnostic;
#[cfg(unix)]
use miette::WrapErr;
use std::path::Path;

/// Write `contents` to `base/relative`, creating parent directories as needed.
///
/// Refuses any `relative` path that is absolute or contains a `..` component — backends should
/// never produce such paths, but this guards against a capability-matrix or backend bug that
/// would otherwise silently write files outside the dist directory.
pub(crate) fn write_file(base: &Path, relative: &Path, contents: &[u8]) -> miette::Result<()> {
    check_relative(relative)?;
    let path = base.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).into_diagnostic()?;
    }
    std::fs::write(&path, contents).into_diagnostic()
}

/// Refuse an output path that is absolute or climbs out of its base with `..`.
pub(crate) fn check_relative(relative: &Path) -> miette::Result<()> {
    use std::path::Component;
    for c in relative.components() {
        match c {
            Component::ParentDir => {
                return Err(miette::miette!(
                    "refusing to write `{}`: path contains a `..` component",
                    relative.display()
                ));
            },
            Component::RootDir | Component::Prefix(_) => {
                return Err(miette::miette!(
                    "refusing to write `{}`: path must be relative",
                    relative.display()
                ));
            },
            Component::CurDir | Component::Normal(_) => {},
        }
    }
    Ok(())
}

pub(crate) fn write_member(
    base: &Path,
    relative: &Path,
    contents: &[u8],
    mode: u32,
) -> miette::Result<()> {
    write_file(base, relative, contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = base.join(relative);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
            .into_diagnostic()
            .wrap_err_with(|| format!("setting mode {mode:o} on {}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    Ok(())
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
