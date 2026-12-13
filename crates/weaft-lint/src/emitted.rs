//! Discover files by the compiler's root-relative output layout.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::config::path_prefix_matches;
use crate::context::CheckedFile;
use crate::discovery::{Discovered, Discovery, is_evidence};
use crate::hosts::emitted_project_kind;
use crate::run::ToolError;
use crate::walk::{self, FileFailure};

/// Directories eligible for Codex chains and unsupported files to report.
#[derive(Default)]
pub struct Scope {
    pub directories: Vec<PathBuf>,
    pub skipped: Vec<(String, &'static str)>,
}

/// The outcome of walking a single host's output directory.
pub struct Collection {
    pub inventory: walk::Collection,
    pub scope: Scope,
}

/// Walk the output tree independently of the installed discovery layouts.
pub fn collect(root: &Path, host: &str, exclude: &[String]) -> Result<Collection, ToolError> {
    let mut scan = Collection {
        inventory: walk::Collection {
            files: Vec::new(),
            failures: Vec::new(),
            skipped: Vec::new(),
            discovery: Discovery::default(),
        },
        scope: Scope::default(),
    };
    let files = collect_paths(root, exclude, &mut scan.scope)?;
    let mut evidence: BTreeMap<_, _> = files
        .keys()
        .filter(|path| path.to_str().is_some())
        .filter_map(|path| {
            let rel = walk::slash_path(path);
            if !is_evidence(&rel) {
                return None;
            }
            walk::read_evidence(root, &root.join(path)).map(|read| (rel, read))
        })
        .collect();
    scan.inventory.discovery = Discovery::new(
        evidence
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_deref().ok())),
        Some(host),
    );
    scan.inventory.discovery.record_symlinks(
        files
            .iter()
            .filter(|(path, link)| **link && path.to_str().is_some())
            .map(|(path, _)| walk::slash_path(path))
            .collect(),
    );
    for (path, link) in files {
        let Some((rel, found)) = scan.classify_input(root, host, &path)? else {
            continue;
        };
        let abs = root.join(&path);
        if link && !scan.inspect_link(root, &abs, &rel, &found) {
            continue;
        }
        let read = evidence
            .remove(&rel)
            .unwrap_or_else(|| fs::read_to_string(&abs));
        scan.read_file(abs, rel, &found, read)?;
    }
    scan.scope.skipped.sort_unstable();
    Ok(scan)
}

fn collect_paths(
    root: &Path,
    exclude: &[String],
    scope: &mut Scope,
) -> Result<BTreeMap<PathBuf, bool>, ToolError> {
    let mut files = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        let relative = walk::relative_path(root, &directory)?;
        if !relative.starts_with("plugins") {
            scope.directories.push(directory.clone());
        }
        let children = fs::read_dir(&directory)
            .map_err(|error| ToolError::io("open directory", &directory, &error))?;
        let mut children = children
            .collect::<io::Result<Vec<_>>>()
            .map_err(|error| ToolError::io("list directory", &directory, &error))?;
        children.sort_by_cached_key(fs::DirEntry::file_name);
        for child in children {
            let path = child.path();
            let relative = walk::relative_path(root, &path)?;
            let kind = child
                .file_type()
                .map_err(|error| ToolError::io("inspect directory entry", &path, &error))?;
            if !exclude.is_empty() && excluded(&relative, kind.is_dir(), exclude) {
                continue;
            }
            if kind.is_dir() && child.file_name() != ".git" {
                pending.push(path);
            } else if kind.is_file() || kind.is_symlink() {
                files.insert(relative, kind.is_symlink());
            }
        }
    }
    Ok(files)
}

/// A directory prefix excludes the emitted files below it.
fn excluded(relative: &Path, directory: bool, exclude: &[String]) -> bool {
    let mut prefix = walk::slash_path(relative);
    if directory {
        prefix.push('/');
    }
    exclude
        .iter()
        .any(|pattern| path_prefix_matches(&prefix, pattern))
}

fn unsupported_reason(host: &str, rel: &str) -> Option<&'static str> {
    if let Some(Err(reason)) = emitted_project_kind(host, rel) {
        return Some(reason);
    }
    rel.strip_prefix("plugins/")
        .is_some_and(|path| path.contains('/'))
        .then_some("unrecognized plugin collection file")
}

impl Collection {
    fn classify_input(
        &mut self,
        root: &Path,
        host: &str,
        path: &Path,
    ) -> Result<Option<(String, Discovered)>, ToolError> {
        let rel = walk::slash_path(path);
        let found = self.inventory.discovery.classify(&rel);
        let unsupported = found
            .is_none()
            .then(|| unsupported_reason(host, &rel))
            .flatten();
        if path.to_str().is_none() {
            if found.as_ref().is_some_and(|found| found.automatic) {
                self.scope
                    .skipped
                    .push((rel, "file path is not valid UTF-8"));
                return Ok(None);
            }
            if found.is_some() || unsupported.is_some() {
                return Err(ToolError::new(format!(
                    "file path {} is not valid UTF-8",
                    root.join(path).display()
                )));
            }
        }
        if let Some(reason) = unsupported {
            self.scope.skipped.push((rel, reason));
            return Ok(None);
        }
        Ok(found.map(|found| (rel, found)))
    }

    /// Resolve links without changing their installed or reported names.
    fn inspect_link(&mut self, root: &Path, abs: &Path, rel: &str, found: &Discovered) -> bool {
        let regular = if found.automatic {
            walk::contained_regular_file(root, abs)
        } else {
            fs::metadata(abs).map(|metadata| metadata.is_file())
        };
        match regular {
            Ok(regular) => regular,
            Err(error) if found.automatic => {
                self.scope
                    .skipped
                    .push((rel.to_owned(), walk::skipped_read_reason(&error)));
                false
            },
            Err(error) if error.kind() == ErrorKind::NotFound => false,
            Err(error) => {
                self.inventory.failures.push(FileFailure {
                    abs: abs.to_owned(),
                    rel: rel.to_owned(),
                    entry: Some(found.entry),
                    regular: false,
                    error: ToolError::io("inspect file link", abs, &error),
                });
                false
            },
        }
    }

    /// Newly discovered files report read failures in the inventory.
    fn read_file(
        &mut self,
        abs: PathBuf,
        rel: String,
        found: &Discovered,
        read: io::Result<String>,
    ) -> Result<(), ToolError> {
        match read {
            Ok(contents) => self.inventory.files.push(CheckedFile {
                abs,
                rel,
                kind: found.entry.kind,
                reported_kind: found.entry.kind,
                entry: Some(found.entry),
                contents,
                frontmatter: None,
            }),
            Err(error) if found.automatic => {
                self.scope
                    .skipped
                    .push((rel, walk::skipped_read_reason(&error)));
            },
            Err(error) => {
                let diagnostic = ToolError::io("read file", &abs, &error);
                if error.kind() == ErrorKind::InvalidData {
                    return Err(diagnostic);
                }
                self.inventory.failures.push(FileFailure {
                    abs,
                    rel,
                    entry: Some(found.entry),
                    regular: true,
                    error: diagnostic,
                });
            },
        }
        Ok(())
    }
}
