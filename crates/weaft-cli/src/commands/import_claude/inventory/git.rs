//! Git index execute bits, read without consulting working-tree filters or monitors.

use super::ModeEvidence;
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) struct Index {
    entries: BTreeMap<PathBuf, Option<bool>>,
    unavailable: Option<&'static str>,
}

impl Index {
    pub(super) fn read(root: &Path) -> Self {
        match read_index(root) {
            Ok(entries) => Self {
                entries,
                unavailable: None,
            },
            Err(reason) => Self {
                entries: BTreeMap::new(),
                unavailable: Some(reason),
            },
        }
    }

    pub(super) fn mode(&self, path: &Path, checkout: Option<bool>) -> (bool, ModeEvidence) {
        let index = match self.entries.get(path) {
            Some(&Some(executable)) => {
                return (
                    executable,
                    ModeEvidence::GitIndex {
                        executable,
                        checkout,
                    },
                );
            },
            Some(None) => "Git index entry is unmerged or not a regular file",
            None => self
                .unavailable
                .unwrap_or("path has no matching Git index entry"),
        };
        (
            checkout.unwrap_or(false),
            ModeEvidence::Checkout {
                executable: checkout,
                index,
            },
        )
    }
}

fn read_index(root: &Path) -> Result<BTreeMap<PathBuf, Option<bool>>, &'static str> {
    let absolute = std::path::absolute(root).map_err(|_| "could not resolve plugin source path")?;
    if !has_git_marker(&absolute)? {
        return Err("no enclosing Git working tree found");
    }
    let mut git = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            git.env_remove(name);
        }
    }
    let output = git
        .current_dir(root)
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "ls-files",
            "--stage",
            "-z",
            "--",
            ".",
        ])
        .output()
        .map_err(|_| "could not run Git for index evidence")?;
    if !output.status.success() {
        return Err("Git index evidence unavailable");
    }
    let mut entries = BTreeMap::new();
    for entry in output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let tab = entry
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or("invalid Git index record")?;
        let Some(path) = index_path(&entry[tab + 1..]) else {
            continue;
        };
        let header = &entry[..tab];
        let executable = match header {
            [b'1', b'0', b'0', b'6', b'4', b'4', b' ', .., b' ', b'0'] => Some(false),
            [b'1', b'0', b'0', b'7', b'5', b'5', b' ', .., b' ', b'0'] => Some(true),
            _ => None,
        };
        entries
            .entry(path)
            .and_modify(|mode| *mode = None)
            .or_insert(executable);
    }
    Ok(entries)
}

fn has_git_marker(root: &Path) -> Result<bool, &'static str> {
    for ancestor in root.ancestors() {
        match ancestor.join(".git").symlink_metadata() {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err("Git metadata is a symbolic link");
            },
            Ok(meta) => return Ok(meta.is_dir() || meta.is_file()),
            Err(error) if error.kind() == ErrorKind::NotFound => {},
            Err(_) => return Err("could not inspect Git metadata"),
        }
    }
    Ok(false)
}

#[cfg(unix)]
fn index_path(path: &[u8]) -> Option<PathBuf> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    Some(PathBuf::from(OsStr::from_bytes(path)))
}

#[cfg(not(unix))]
fn index_path(path: &[u8]) -> Option<PathBuf> {
    std::str::from_utf8(path).ok().map(PathBuf::from)
}
