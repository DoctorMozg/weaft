//! Filesystem root selection, traversal and installed file reads.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{self, DirEntry, FileType};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

use crate::config::path_prefix_matches;
use crate::context::CheckedFile;
use crate::discovery::{
    Discovered, Discovery, EVIDENCE_PATHS, Entry, FileKind, TABLE, classify_installed, is_evidence,
};
use crate::run::ToolError;

const HOST_DIRS: &[&str] = &[".claude", ".cursor", ".opencode", ".agents"];
const EXCLUDED_DIRS: &[&str] = &["node_modules", "target", "vendor", ".venv", "dist"];

/// Select the nearest Git root, unless the caller chose a root.
pub fn resolve_root(cwd: &Path, root: Option<&Path>) -> Result<PathBuf, ToolError> {
    if let Some(root) = root {
        let root = cwd.join(root);
        let metadata = fs::metadata(&root)
            .map_err(|error| ToolError::io("inspect scan root", &root, &error))?;
        if !metadata.is_dir() {
            return Err(ToolError::new(format!(
                "scan root {} is not a directory",
                root.display()
            )));
        }
        return normalize_input(&root);
    }

    for directory in cwd.ancestors() {
        if has_git_marker(directory)? {
            return Ok(directory.to_owned());
        }
    }
    Ok(cwd.to_owned())
}

/// Cancel parent components without rewriting unrelated installed path segments.
pub(crate) fn normalize_input(path: &Path) -> Result<PathBuf, ToolError> {
    let mut normalized = PathBuf::new();
    for part in path.components() {
        if part != Component::ParentDir {
            normalized.push(part);
            continue;
        }
        if normalized.parent().is_none() {
            continue;
        }

        let metadata = fs::symlink_metadata(&normalized)
            .map_err(|error| ToolError::io("resolve input", path, &error))?;
        let redirects = metadata.is_symlink();
        #[cfg(windows)]
        let redirects = {
            use std::os::windows::fs::MetadataExt;

            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            redirects || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        };
        // Only a redirect on the directory being removed changes its parent.
        if redirects {
            normalized = normalized
                .canonicalize()
                .map_err(|error| ToolError::io("resolve input", path, &error))?;
        }
        normalized.pop();
    }
    Ok(normalized)
}

/// Worktrees use a file where ordinary checkouts use a directory.
fn has_git_marker(directory: &Path) -> Result<bool, ToolError> {
    let path = directory.join(".git");
    match fs::metadata(&path) {
        Ok(metadata) => Ok(metadata.is_file() || metadata.is_dir()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(ToolError::io("inspect Git marker", &path, &error)),
    }
}

/// Native inventory and I/O errors whose handling depends on the selected hosts.
pub struct Collection {
    pub files: Vec<CheckedFile>,
    pub failures: Vec<FileFailure>,
    pub skipped: Vec<(String, &'static str)>,
    pub discovery: Discovery,
}

/// Keep the installed spelling and discovery entry until the host selection is known.
pub struct FileFailure {
    pub abs: PathBuf,
    pub rel: String,
    pub entry: Option<&'static Entry>,
    pub regular: bool,
    pub error: ToolError,
}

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

/// Resolve directory identity while keeping the installed name of an explicit file.
pub(crate) fn root_spelling(
    root: &Path,
    path: &Path,
    file_name: Option<&OsStr>,
    physical_root: &mut Option<PathBuf>,
) -> Result<PathBuf, ToolError> {
    let directory = file_name.and_then(|_| path.parent()).unwrap_or(path);
    if relative_suffix(directory, root).is_some_and(|suffix| suffix.as_os_str().is_empty()) {
        return Ok(path.to_owned());
    }
    let physical_root = match physical_root {
        Some(physical_root) => physical_root,
        None => physical_root.insert(
            root.canonicalize()
                .map_err(|error| ToolError::io("resolve scan root", root, &error))?,
        ),
    };
    let physical_directory = directory
        .canonicalize()
        .map_err(|error| ToolError::io("resolve input directory", directory, &error))?;
    let physical_suffix = relative_suffix(&physical_directory, physical_root);
    if physical_suffix.is_some() && relative_suffix(directory, root) == physical_suffix {
        return Ok(path.to_owned());
    }
    let suffix = match physical_suffix {
        Some(suffix) if suffix.as_os_str().is_empty() => suffix,
        _ => {
            let Some(suffix) = root_alias_suffix(directory, root, physical_root)? else {
                return Ok(path.to_owned());
            };
            suffix
        },
    };
    let mut installed = root.join(suffix);
    if let Some(file_name) = file_name {
        installed.push(file_name);
    }
    Ok(installed)
}

/// Cut the alias prefix while preserving the installed directory names below it.
fn root_alias_suffix<'a>(
    directory: &'a Path,
    root: &Path,
    physical_root: &Path,
) -> Result<Option<&'a Path>, ToolError> {
    for ancestor in directory.ancestors().skip(1) {
        if relative_suffix(ancestor, root).is_some_and(|suffix| suffix.as_os_str().is_empty()) {
            break;
        }
        let resolved = ancestor
            .canonicalize()
            .map_err(|error| ToolError::io("resolve input directory", ancestor, &error))?;
        if relative_suffix(&resolved, physical_root)
            .is_some_and(|suffix| suffix.as_os_str().is_empty())
        {
            return Ok(relative_suffix(directory, ancestor));
        }
    }
    Ok(None)
}

/// A unique path and its discovery entry, ready to be read.
struct Candidate {
    abs: PathBuf,
    layout: Option<Discovered>,
    input: InputFile,
    relative_utf8: bool,
    local: bool,
    legacy_prompt: bool,
}

impl Candidate {
    fn select_layout(
        &mut self,
        rel: &str,
        discovery: &Discovery,
        hosts: Option<&[&str]>,
    ) -> Option<bool> {
        let explicit = matches!(self.input, InputFile::Explicit);
        if self.layout.as_ref().is_some_and(|layout| !layout.automatic) {
            return Some(false);
        }
        let found = self
            .layout
            .take()
            .or_else(|| self.local.then(|| discovery.classify(rel)).flatten());
        if let Some(found) = found.filter(|found| found.automatic) {
            if hosts.is_some_and(|hosts| {
                !hosts
                    .iter()
                    .any(|host| discovery.reads_native_layout(host, found.entry, rel))
            }) {
                return explicit.then_some(false);
            }
            self.layout = Some(found);
            self.legacy_prompt = explicit;
            return Some(!explicit);
        }
        explicit.then_some(false)
    }

    fn checked(self, rel: String, contents: String) -> CheckedFile {
        let entry = self.layout.map(|layout| layout.entry);
        let kind = entry.map_or(FileKind::Prompt, |entry| entry.kind);
        let reported_kind = if self.legacy_prompt {
            FileKind::Prompt
        } else {
            kind
        };
        CheckedFile {
            rel,
            abs: self.abs,
            kind,
            reported_kind,
            entry,
            contents,
            frontmatter: None,
        }
    }

    fn failure(self, rel: String, regular: bool, error: ToolError) -> FileFailure {
        FileFailure {
            abs: self.abs,
            rel,
            entry: self.layout.map(|layout| layout.entry),
            regular,
            error,
        }
    }
}

impl Collection {
    fn skip_foreign_marketplace(
        &mut self,
        root: &Path,
        candidate: &Candidate,
        rel: &str,
        hosts: Option<&[&str]>,
    ) -> bool {
        if !candidate.local || !candidate.relative_utf8 {
            return false;
        }
        let Some((_, entry)) = self.discovery.local_marketplace(rel) else {
            return false;
        };
        let target = candidate
            .abs
            .parent()
            .and_then(|parent| checkout_boundary(root, parent).ok().flatten())
            .and_then(|checkout| native_evidence_target(checkout, &candidate.abs));
        if target.is_none_or(|(_, same_checkout)| same_checkout) {
            return false;
        }
        if hosts.is_none_or(|hosts| entry.primary.is_some_and(|host| hosts.contains(&host))) {
            self.skipped.push((
                rel.to_owned(),
                "marketplace index points outside its checkout",
            ));
        }
        true
    }

    fn inspect_link(
        &mut self,
        root: &Path,
        candidate: &Candidate,
        rel: &str,
        automatic: bool,
    ) -> bool {
        let regular = if automatic {
            contained_regular_file(root, &candidate.abs)
        } else {
            link_to_regular_file(&candidate.abs)
        };
        match regular {
            Ok(regular) => regular,
            Err(error) if automatic => {
                self.skipped
                    .push((rel.to_owned(), skipped_read_reason(&error)));
                false
            },
            Err(error) => {
                self.failures.push(FileFailure {
                    abs: candidate.abs.clone(),
                    rel: rel.to_owned(),
                    entry: candidate.layout.as_ref().map(|layout| layout.entry),
                    regular: false,
                    error: ToolError::io("inspect file link", &candidate.abs, &error),
                });
                false
            },
        }
    }

    fn record_read(
        &mut self,
        rel: String,
        candidate: Candidate,
        read: io::Result<String>,
        automatic: bool,
    ) -> Result<(), ToolError> {
        match read {
            Ok(contents) => self.files.push(candidate.checked(rel, contents)),
            Err(error) if automatic => {
                self.skipped.push((rel, skipped_read_reason(&error)));
            },
            Err(error) => {
                let diagnostic = ToolError::io("read file", &candidate.abs, &error);
                if error.kind() == ErrorKind::InvalidData {
                    return Err(diagnostic);
                }
                self.failures.push(candidate.failure(rel, true, diagnostic));
            },
        }
        Ok(())
    }
}

/// Explicit files bypass pruning, while walked links need a target check.
#[derive(Clone, Copy)]
enum InputFile {
    Explicit,
    WalkedRegular,
    WalkedLink,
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

/// Where a walk interprets installed paths and whether its start is inside a host layout.
struct WalkScope<'a> {
    boundary: Option<&'a Path>,
    inside_host: bool,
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

/// Stop at the invocation root or the closest nested or external checkout.
fn checkout_boundary<'a>(root: &Path, start: &'a Path) -> Result<Option<&'a Path>, ToolError> {
    for directory in start.ancestors() {
        if relative_suffix(directory, root).is_some_and(|suffix| suffix.as_os_str().is_empty())
            || has_git_marker(directory)?
        {
            return Ok(Some(directory));
        }
    }
    Ok(None)
}

/// Recognize an external markerless host tree only when its path names a discovery layout.
pub(crate) fn markerless_host_root(start: &Path) -> Option<&Path> {
    if start.file_name().is_some_and(is_host_dir) {
        return start.parent();
    }
    for (child, parent) in start.ancestors().zip(start.ancestors().skip(1)) {
        let host_dir = parent.file_name().filter(|name| is_host_dir(name));
        let layout_dir = child.file_name().and_then(OsStr::to_str);
        let (Some(host_dir), Some(layout_dir)) = (host_dir.and_then(OsStr::to_str), layout_dir)
        else {
            continue;
        };
        if TABLE.iter().any(|entry| {
            let mut parts = entry.pattern.split('/');
            parts.next() == Some(host_dir)
                && parts.next() == Some(layout_dir)
                && parts.next().is_some()
        }) {
            return parent.parent();
        }
    }
    None
}

/// Preserve checkout boundaries for pruning and classification, independent of report paths.
fn start_scope<'a>(root: &Path, start: &'a Path) -> Result<Option<WalkScope<'a>>, ToolError> {
    let Some(boundary) = checkout_boundary(root, start)? else {
        return Ok(Some(WalkScope {
            boundary: None,
            inside_host: markerless_host_root(start).is_some(),
        }));
    };
    let ancestors: Vec<_> = start
        .ancestors()
        .take_while(|path| *path != boundary)
        .collect();
    let mut inside_host = false;
    for directory in ancestors.into_iter().rev() {
        let Some(scope) = descend_scope(directory, inside_host)? else {
            return Ok(None);
        };
        inside_host = scope;
    }
    Ok(Some(WalkScope {
        boundary: Some(boundary),
        inside_host,
    }))
}

/// A host directory exempts its descendants from ordinary skip names.
fn descend_scope(path: &Path, inside_host: bool) -> Result<Option<bool>, ToolError> {
    let name = path.file_name().unwrap_or_default();
    if name == ".git"
        || (!inside_host
            && name
                .to_str()
                .is_some_and(|name| EXCLUDED_DIRS.contains(&name)))
        || has_git_marker(path)?
    {
        return Ok(None);
    }
    Ok(Some(inside_host || is_host_dir(name)))
}

fn is_host_dir(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| HOST_DIRS.contains(&name))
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

/// Dangling links and directory links are not regular installed files.
fn link_to_regular_file(path: &Path) -> io::Result<bool> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// A linked manifest or skill marker must belong to its installed checkout.
fn native_evidence_path(checkout: &Path, path: &Path) -> Option<PathBuf> {
    let (resolved, same_checkout) = native_evidence_target(checkout, path)?;
    same_checkout.then_some(resolved)
}

fn native_evidence_target(checkout: &Path, path: &Path) -> Option<(PathBuf, bool)> {
    let checkout = checkout.canonicalize().ok()?;
    let resolved = path.canonicalize().ok()?;
    let parent = resolved.parent()?;
    let same_checkout = relative_suffix(parent, &checkout).is_some()
        && checkout_boundary(&checkout, parent).ok()? == Some(checkout.as_path());
    link_to_regular_file(&resolved)
        .ok()?
        .then_some((resolved, same_checkout))
}

/// Verify a new layout source without accepting a target outside its scan root.
pub(crate) fn contained_regular_file(root: &Path, path: &Path) -> io::Result<bool> {
    let resolved = path.canonicalize()?;
    if !resolved.starts_with(root.canonicalize()?) {
        return Ok(false);
    }
    Ok(fs::metadata(resolved)?.is_file())
}

/// Evidence with unreadable contents still identifies its installed host by path.
pub(crate) fn read_evidence(root: &Path, path: &Path) -> Option<io::Result<String>> {
    match contained_regular_file(root, path) {
        Ok(true) => Some(fs::read_to_string(path)),
        Ok(false) | Err(_) => None,
    }
}

pub(crate) fn skipped_read_reason(error: &io::Error) -> &'static str {
    if error.kind() == ErrorKind::InvalidData {
        "file contents are not valid UTF-8"
    } else {
        "file could not be read"
    }
}

/// Find the longest common absolute prefix on this volume.
fn shared_prefix<'a>(root: &'a Path, path: &'a Path) -> Result<(&'a Path, &'a Path), ToolError> {
    for ancestor in root.ancestors().filter(|ancestor| ancestor.is_absolute()) {
        if let Some(relative) = relative_suffix(path, ancestor) {
            return Ok((ancestor, relative));
        }
    }
    Err(ToolError::new(format!(
        "input {} cannot be made relative to scan root {}",
        path.display(),
        root.display()
    )))
}

/// Compare lexical paths without treating Windows prefix spelling as identity.
fn relative_suffix<'a>(path: &'a Path, base: &Path) -> Option<&'a Path> {
    let relative = path.strip_prefix(base).ok();
    #[cfg(windows)]
    let relative = relative.or_else(|| strip_verbatim_prefix(path, base));
    relative
}

/// Canonicalization can switch Windows drive and UNC paths to verbatim form.
#[cfg(windows)]
fn strip_verbatim_prefix<'a>(path: &'a Path, base: &Path) -> Option<&'a Path> {
    use std::path::Prefix::{Disk, UNC, VerbatimDisk, VerbatimUNC};

    let mut path = path.components();
    let mut base = base.components();
    let (Component::Prefix(path_volume), Component::Prefix(base_volume)) =
        (path.next()?, base.next()?)
    else {
        return None;
    };
    let same_volume = match (path_volume.kind(), base_volume.kind()) {
        (Disk(left), VerbatimDisk(right)) | (VerbatimDisk(left), Disk(right)) => left == right,
        (UNC(left_server, left_share), VerbatimUNC(right_server, right_share))
        | (VerbatimUNC(left_server, left_share), UNC(right_server, right_share)) => {
            left_server == right_server && left_share == right_share
        },
        _ => false,
    };
    if !same_volume || !base.all(|part| path.next() == Some(part)) {
        return None;
    }
    Some(path.as_path())
}

/// Keep explicit paths outside the root representable with parent components.
pub(crate) fn relative_path(root: &Path, path: &Path) -> Result<PathBuf, ToolError> {
    let (base, suffix) = shared_prefix(root, path)?;
    let mut relative = PathBuf::new();
    for _ in root.ancestors().take_while(|parent| *parent != base) {
        relative.push("..");
    }
    relative.push(suffix);
    Ok(relative)
}

/// Use slash separators without treating Unix backslashes as separators.
pub(crate) fn slash_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::ParentDir | Component::Normal(_) => {
                Some(component.as_os_str().to_string_lossy())
            },
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
