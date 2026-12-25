use super::model::{HookAdvisory, HookAdvisoryKind, HookDocument};
use crate::diag::{HookSourceError, WeftError};
use crate::ir::Artifact;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;

/// Load a root's `hooks/` folder: the one regular `hooks/hooks.json` becomes a Hook artifact.
/// Links and Markdown fail the load; other entries only produce an advisory.
pub(crate) fn load_hooks_dir(
    root: &Path,
    containment: Option<(&str, &Path)>,
) -> Result<(Option<Artifact>, Vec<HookAdvisory>), WeftError> {
    let dir = root.join("hooks");
    let meta = match std::fs::symlink_metadata(&dir) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, Vec::new())),
        Err(source) => return Err(WeftError::Read { path: dir, source }),
    };
    if meta.file_type().is_symlink() {
        return Err(source_error(&dir, "`hooks/` must not be a symbolic link"));
    }
    if !meta.is_dir() {
        return Err(source_error(
            &dir,
            "`hooks` must be a directory holding hooks/hooks.json",
        ));
    }
    let mut scan = Scan::default();
    scan_dir(&dir, true, &mut scan)?;
    let Some(json) = scan.json else {
        return Ok((None, scan.advisories));
    };
    let src = match containment {
        Some((plugin, canonical_root)) => {
            let contained = crate::fs::check_contained_path(plugin, root, &json, canonical_root)?;
            crate::fs::read(&contained)?
        },
        None => crate::fs::read(&json)?,
    };
    let parsed = HookDocument::parse_source(&json, &src)?;
    scan.advisories.extend(parsed.advisories);
    let mut artifact = Artifact::from_file_singleton(
        ArtifactKind::Hook,
        "hooks",
        yaml_serde::Value::String(src),
        json,
    );
    artifact.frontmatter.when = parsed.when;
    Ok((Some(artifact), scan.advisories))
}

#[derive(Default)]
struct Scan {
    json: Option<PathBuf>,
    advisories: Vec<HookAdvisory>,
}

fn source_error(path: &Path, reason: &str) -> WeftError {
    WeftError::HookSource(HookSourceError {
        path: path.to_path_buf(),
        pointer: String::new(),
        message: format!("{reason}; hooks are declared in a regular hooks/hooks.json"),
    })
}

/// Walk `dir` in sorted order. Only direct entries of `hooks/` are reported as unrelated.
fn scan_dir(dir: &Path, top: bool, scan: &mut Scan) -> Result<(), WeftError> {
    let read_error = |source| WeftError::Read {
        path: dir.to_path_buf(),
        source,
    };
    let mut entries = std::fs::read_dir(dir)
        .map_err(read_error)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(read_error)?;
    entries.sort();
    for path in entries {
        let file_type = std::fs::symlink_metadata(&path)
            .map_err(|source| WeftError::Read {
                path: path.clone(),
                source,
            })?
            .file_type();
        if file_type.is_symlink() {
            return Err(source_error(
                &path,
                "symbolic links are not allowed under hooks/",
            ));
        }
        if top && path.file_name().is_some_and(|n| n == "hooks.json") {
            if !file_type.is_file() {
                return Err(source_error(
                    &path,
                    "hooks/hooks.json must be a regular file",
                ));
            }
            scan.json = Some(path);
            continue;
        }
        if file_type.is_file() && path.extension().is_some_and(|e| e == "md") {
            return Err(source_error(&path, "Markdown hook files are not read"));
        }
        if top {
            scan.advisories.push(HookAdvisory {
                path: path.clone(),
                pointer: String::new(),
                kind: HookAdvisoryKind::UnrelatedFile,
            });
        }
        if file_type.is_dir() {
            scan_dir(&path, false, scan)?;
        }
    }
    Ok(())
}
