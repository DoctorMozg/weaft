//! Walk the scan root, collecting installed files and the evidence that selects their layout.

mod boundary;
mod candidate;
mod root;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirEntry, FileType};
use std::io;
use std::path::{Path, PathBuf};

use self::boundary::{checkout_boundary, descend_scope, native_evidence_path, start_scope};
use self::candidate::{Candidate, InputFile};
use self::root::relative_suffix;
use crate::discovery::{Discovered, Discovery, EVIDENCE_PATHS, classify_installed, is_evidence};
use crate::error::ToolError;
use crate::paths::path_prefix_matches;

pub(crate) use self::boundary::{
    contained_regular_file, markerless_host_root, read_evidence, skipped_read_reason,
};
pub use self::candidate::{Collection, FileFailure};
pub(crate) use self::root::{
    normalize_input, relative_path, resolve_root, root_spelling, slash_path,
};

/// Discover, deduplicate and read the requested files in report order.
pub fn collect(
    root: &Path,
    cwd: &Path,
    inputs: &[PathBuf],
    exclude: &[String],
    hosts: Option<&[&str]>,
) -> Result<Collection, ToolError> {
    let mut scan = Scan {
        root,
        exclude,
        files: BTreeMap::new(),
        evidence_roots: BTreeSet::new(),
        native_links: BTreeSet::new(),
        nested_checkouts: BTreeSet::new(),
    };

    if inputs.is_empty() {
        scan.walk(root)?;
    }
    let mut physical_root = None;
    for input in inputs {
        let input = cwd.join(input);
        // Probe first so a trailing slash or dot still requires a directory.
        let metadata =
            fs::metadata(&input).map_err(|error| ToolError::io("inspect input", &input, &error))?;
        let path = normalize_input(&input)?;
        if metadata.is_dir() {
            let directory = root_spelling(root, &path, None, &mut physical_root)?;
            scan.add_evidence_ancestors(&directory)?;
            scan.walk(&directory)?;
        } else if metadata.is_file() {
            let installed = root_spelling(root, &path, path.file_name(), &mut physical_root)?;
            let directory = installed.parent().unwrap_or(&installed);
            let boundary = checkout_boundary(root, directory)?;
            scan.add_evidence_ancestors(directory)?;
            scan.add_file(installed.clone(), InputFile::Explicit, boundary)?;
        } else {
            return Err(ToolError::new(format!(
                "input {} is not a regular file or directory",
                path.display()
            )));
        }
    }

    scan.read_files(hosts)
}

/// Collect paths before reading so overlaps never check a file twice.
struct Scan<'a> {
    root: &'a Path,
    exclude: &'a [String],
    files: BTreeMap<String, Candidate>,
    evidence_roots: BTreeSet<PathBuf>,
    native_links: BTreeSet<String>,
    nested_checkouts: BTreeSet<String>,
}

impl Scan<'_> {
    /// Probe evidence only along the selected path's own checkout ancestry.
    fn add_evidence_ancestors(&mut self, directory: &Path) -> Result<(), ToolError> {
        if relative_suffix(directory, self.root).is_none() {
            return Ok(());
        }
        let boundary = checkout_boundary(self.root, directory)?.unwrap_or(self.root);
        if let Some(relative) = relative_suffix(boundary, self.root)
            .filter(|path| !path.as_os_str().is_empty() && path.to_str().is_some())
        {
            self.nested_checkouts.insert(slash_path(relative));
        }
        for directory in directory.ancestors() {
            self.evidence_roots.insert(directory.to_owned());
            if directory == boundary || directory == self.root {
                break;
            }
        }
        Ok(())
    }

    fn collect_evidence(&self) -> BTreeMap<String, io::Result<String>> {
        let mut evidence = BTreeMap::new();
        for (rel, candidate) in &self.files {
            if candidate.local && candidate.relative_utf8 && is_evidence(rel) {
                if let Some(read) = self.read_native_evidence(&candidate.abs, &candidate.abs) {
                    evidence.insert(rel.to_owned(), read);
                }
            }
        }
        for directory in &self.evidence_roots {
            for suffix in EVIDENCE_PATHS {
                let path = directory.join(suffix);
                let Ok(relative) = relative_path(self.root, &path) else {
                    continue;
                };
                if relative.to_str().is_none() {
                    continue;
                }
                let rel = slash_path(&relative);
                if evidence.contains_key(&rel)
                    || self
                        .exclude
                        .iter()
                        .any(|prefix| path_prefix_matches(&rel, prefix))
                {
                    continue;
                }
                if let Some(read) = self.read_native_evidence(&path, directory) {
                    evidence.insert(rel, read);
                }
            }
        }
        evidence
    }

    fn read_native_evidence(&self, path: &Path, local_to: &Path) -> Option<io::Result<String>> {
        let checkout = checkout_boundary(self.root, path.parent()?).ok()??;
        // A probed vendor directory can itself be a separate checkout.
        relative_suffix(local_to, checkout)?;
        let resolved = native_evidence_path(checkout, path)?;
        Some(fs::read_to_string(resolved))
    }

    fn read_files(mut self, hosts: Option<&[&str]>) -> Result<Collection, ToolError> {
        let mut evidence = self.collect_evidence();
        let mut discovery = Discovery::native(
            evidence
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_deref().ok())),
            std::mem::take(&mut self.nested_checkouts),
            |checkout, parent, name| {
                let checkout = self.root.join(checkout);
                let skill = self.root.join(parent).join("skills").join(name);
                checkout_boundary(&checkout, &skill)
                    .is_ok_and(|boundary| boundary == Some(checkout.as_path()))
                    && native_evidence_path(&checkout, &skill.join("SKILL.md")).is_some()
            },
        );
        discovery.record_symlinks(std::mem::take(&mut self.native_links));
        let mut collection = Collection {
            files: Vec::new(),
            failures: Vec::new(),
            skipped: Vec::new(),
            discovery,
        };
        for (rel, mut candidate) in std::mem::take(&mut self.files) {
            if !evidence.contains_key(&rel)
                && collection.skip_foreign_marketplace(self.root, &candidate, &rel, hosts)
            {
                continue;
            }
            let Some(automatic) = candidate.select_layout(&rel, &collection.discovery, hosts)
            else {
                continue;
            };
            if !candidate.relative_utf8 {
                if automatic {
                    collection
                        .skipped
                        .push((rel, "file path is not valid UTF-8"));
                    continue;
                }
                return Err(ToolError::new(format!(
                    "file path {} is not valid UTF-8",
                    candidate.abs.display()
                )));
            }
            if matches!(candidate.input, InputFile::WalkedLink)
                && !collection.inspect_link(self.root, &candidate, &rel, automatic)
            {
                continue;
            }
            let read = evidence
                .remove(&rel)
                .unwrap_or_else(|| fs::read_to_string(&candidate.abs));
            collection.record_read(rel, candidate, read, automatic)?;
        }
        Ok(collection)
    }

    /// Walk down without opening excluded or nested Git directories.
    fn walk(&mut self, start: &Path) -> Result<(), ToolError> {
        if self.excluded_directory(start) {
            return Ok(());
        }
        let Some(scope) = start_scope(self.root, start)? else {
            return Ok(());
        };
        let mut pending = vec![(start.to_owned(), scope.inside_host)];

        while let Some((directory, inside_host)) = pending.pop() {
            for entry in read_children(&directory)? {
                let path = entry.path();
                let file_type = entry
                    .file_type()
                    .map_err(|error| ToolError::io("inspect directory entry", &path, &error))?;
                if file_type.is_dir() {
                    if self.excluded_directory(&path) {
                        continue;
                    }
                    if let Some(inside_host) = descend_scope(&path, inside_host)? {
                        // Exemptions are relative to the invocation root even in ancestor walks.
                        let inside_host = inside_host
                            && relative_suffix(&path, self.root)
                                .is_none_or(|suffix| !suffix.as_os_str().is_empty());
                        pending.push((path, inside_host));
                    }
                } else if let Some(input) = walked_file(file_type) {
                    self.add_file(path, input, scope.boundary)?;
                }
            }
        }
        Ok(())
    }

    /// Match directory prefixes against descendants, even inside a host directory.
    fn excluded_directory(&self, path: &Path) -> bool {
        // An ancestor walk may still reach in-root paths with different report prefixes.
        if self.exclude.is_empty()
            || relative_suffix(self.root, path).is_some_and(|suffix| !suffix.as_os_str().is_empty())
        {
            return false;
        }
        // A directory on another volume has no report prefix. Files still require one.
        relative_path(self.root, path).is_ok_and(|relative| {
            let mut rel = slash_path(&relative);
            if !rel.is_empty() {
                rel.push('/');
            }
            self.exclude
                .iter()
                .any(|prefix| path_prefix_matches(&rel, prefix))
        })
    }

    /// Keep the installed name when inspecting a file symlink.
    fn add_file(
        &mut self,
        abs: PathBuf,
        input: InputFile,
        boundary: Option<&Path>,
    ) -> Result<(), ToolError> {
        let relative = relative_path(self.root, &abs)?;
        let rel = slash_path(&relative);
        if !matches!(input, InputFile::Explicit)
            && self
                .exclude
                .iter()
                .any(|prefix| path_prefix_matches(&rel, prefix))
        {
            return Ok(());
        }
        let local = relative_suffix(&abs, self.root).is_some()
            && boundary.is_none_or(|checkout| relative_suffix(checkout, self.root).is_some());
        let relative_utf8 = relative.to_str().is_some();
        if local && relative_utf8 && boundary.is_none_or(|checkout| checkout == self.root) {
            let link = match input {
                InputFile::WalkedLink => true,
                InputFile::WalkedRegular => false,
                InputFile::Explicit => {
                    fs::symlink_metadata(&abs).is_ok_and(|metadata| metadata.is_symlink())
                },
            };
            if link {
                self.native_links.insert(rel.clone());
            }
        }
        let layout = self.classify_file(&abs, &rel, boundary);
        if layout.is_none()
            && !matches!(input, InputFile::Explicit)
            && ![".md", ".mdc", ".markdown", ".txt", ".json"]
                .iter()
                .any(|suffix| rel.ends_with(suffix))
        {
            return Ok(());
        }
        let candidate = Candidate {
            abs,
            layout,
            input,
            relative_utf8,
            local,
            legacy_prompt: false,
        };
        if matches!(input, InputFile::Explicit) {
            self.files.insert(rel, candidate);
        } else {
            self.files.entry(rel).or_insert(candidate);
        }
        Ok(())
    }

    /// Classify from the same installed layout regardless of which input reached the file.
    fn classify_file(&self, file: &Path, rel: &str, boundary: Option<&Path>) -> Option<Discovered> {
        let inside_root = relative_suffix(file, self.root).is_some();
        let installed_root = boundary
            .filter(|checkout| !inside_root || relative_suffix(self.root, checkout).is_none())
            .unwrap_or(self.root);
        if let Some(path) = relative_suffix(file, installed_root) {
            return classify_installed(&slash_path(path));
        }

        // An inner host directory can be an ordinary folder in a matching outer layout.
        let mut directory = file.parent();
        while let Some(outer) = directory.and_then(markerless_host_root) {
            if let Some(entry) =
                relative_suffix(file, outer).and_then(|path| classify_installed(&slash_path(path)))
            {
                return Some(entry);
            }
            directory = Some(outer);
        }
        classify_installed(rel)
    }
}

/// Visit siblings in a consistent order even when an I/O error stops a scan.
fn read_children(directory: &Path) -> Result<Vec<DirEntry>, ToolError> {
    let mut entries = fs::read_dir(directory)
        .map_err(|error| ToolError::io("open directory", directory, &error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| ToolError::io("list directory", directory, &error))?;
    entries.sort_by_cached_key(DirEntry::file_name);
    Ok(entries)
}

fn walked_file(file_type: FileType) -> Option<InputFile> {
    if file_type.is_file() {
        Some(InputFile::WalkedRegular)
    } else if file_type.is_symlink() {
        Some(InputFile::WalkedLink)
    } else {
        None
    }
}

#[cfg(test)]
mod collect_tests;
#[cfg(test)]
mod root_tests;
