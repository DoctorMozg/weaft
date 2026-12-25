use crate::diag::WeftError;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// A discovered asset file, paired with its path relative to the `assets/` dir.
#[derive(Debug, Clone)]
pub struct Asset {
    /// Path relative to the `assets/` directory (e.g. `reference.md`).
    pub relative: PathBuf,
    /// Absolute source path.
    pub absolute: PathBuf,
}

/// The project's `assets/` directory, if it exists.
fn assets_dir(root: &Path) -> Option<PathBuf> {
    let dir = root.join("assets");
    dir.is_dir().then_some(dir)
}

/// List every file under the project's `assets/` directory (recursively).
pub fn list_assets(root: &Path) -> Result<Vec<Asset>, WeftError> {
    let Some(dir) = assets_dir(root) else {
        return Ok(Vec::new());
    };
    walk_assets(&dir, false)
}

/// List assets for publication, reporting failures to inspect or traverse the tree.
pub fn list_assets_strict(root: &Path) -> Result<Vec<Asset>, WeftError> {
    let dir = root.join("assets");
    match std::fs::metadata(&dir) {
        Ok(metadata) if metadata.is_dir() => walk_assets(&dir, true),
        Ok(_) => Ok(Vec::new()),
        Err(source) if source.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(source) => Err(WeftError::Read { path: dir, source }),
    }
}

fn walk_assets(dir: &Path, strict: bool) -> Result<Vec<Asset>, WeftError> {
    let mut out = Vec::new();
    for entry in WalkDir::new(dir) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) if strict => {
                return Err(WeftError::Read {
                    path: error.path().unwrap_or(dir).to_path_buf(),
                    source: error.into(),
                });
            },
            Err(_) => continue,
        };
        if entry.file_type().is_file() {
            let absolute = entry.path().to_path_buf();
            let relative = absolute
                .strip_prefix(dir)
                .unwrap_or(&absolute)
                .to_path_buf();
            out.push(Asset { relative, absolute });
        }
    }
    out.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(out)
}

/// Read an asset's bytes.
pub fn read_bytes(path: &Path) -> Result<Vec<u8>, WeftError> {
    std::fs::read(path).map_err(|source| WeftError::Read {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
#[path = "assets_tests.rs"]
mod tests;
