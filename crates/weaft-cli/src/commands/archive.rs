use super::gate::{ClaimProvenance, reservation_exempt};
use icu_casemap::CaseMapper;
use miette::{IntoDiagnostic, Result, WrapErr, bail, miette};
use rawzip::ZipArchiveWriter;
use rawzip::time::UtcDateTime;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use unicode_normalization::UnicodeNormalization;

const FIXED_MODIFIED: i64 = 315_532_800;
const MAX_CLASSIC_VALUE: u64 = u32::MAX as u64 - 1;
const CENTRAL_HEADER_BYTES: u64 = 46;
const CENTRAL_TIMESTAMP_BYTES: u64 = 9;
const CLASSIC_DESCRIPTOR_BYTES: u64 = 16;

pub(super) struct ArchiveEntry {
    name: PathBuf,
    contents: ArchiveContents,
    mode: u32,
}

enum ArchiveContents {
    Bytes(Vec<u8>),
    File(PathBuf),
    Directory,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EntryKind {
    File,
    Directory,
}

impl ArchiveEntry {
    pub(super) fn bytes(name: PathBuf, contents: Vec<u8>) -> Self {
        Self {
            name,
            contents: ArchiveContents::Bytes(contents),
            mode: 0o644,
        }
    }

    pub(super) fn file(name: PathBuf, source: PathBuf) -> Self {
        Self {
            name,
            contents: ArchiveContents::File(source),
            mode: 0o644,
        }
    }

    pub(super) fn directory(name: PathBuf) -> Self {
        Self {
            name,
            contents: ArchiveContents::Directory,
            mode: 0o755,
        }
    }

    pub(super) fn with_mode(mut self, mode: u32) -> Self {
        self.mode = mode;
        self
    }

    fn kind(&self) -> EntryKind {
        match self.contents {
            ArchiveContents::Bytes(_) | ArchiveContents::File(_) => EntryKind::File,
            ArchiveContents::Directory => EntryKind::Directory,
        }
    }
}

/// Apply the class-relative executable convention shared by host and source archives.
pub(super) fn file_mode(relative: &Path) -> u32 {
    if relative
        .components()
        .any(|part| part.as_os_str() == "scripts")
        || relative
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.as_bytes().ends_with(b".sh"))
    {
        0o755
    } else {
        0o644
    }
}

pub(super) fn validate_component(name: &OsStr) -> Result<&str> {
    let text = name
        .to_str()
        .ok_or_else(|| miette!("archive path component {name:?} is not valid UTF-8"))?;
    if text.is_empty()
        || text.ends_with(['.', ' '])
        || text.chars().any(|ch| {
            ch <= '\u{1f}' || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        || is_windows_device(text)
    {
        bail!("invalid archive path component {text:?}");
    }
    Ok(text)
}

fn is_windows_device(name: &str) -> bool {
    let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || matches!(
        stem.strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT")),
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

struct InventoryClaim<'a> {
    spelling: &'a str,
    kind: EntryKind,
    origin: Option<ArchiveOrigin<'a>>,
}

struct InventoryNode<'a> {
    index: usize,
    claims: Vec<InventoryClaim<'a>>,
}

#[derive(Clone, Copy)]
pub(super) struct ArchiveOrigin<'a> {
    pub authored: &'a str,
    pub companion: bool,
    pub provenance: ClaimProvenance<'a>,
}

fn origins_exempt(first: Option<ArchiveOrigin<'_>>, second: Option<ArchiveOrigin<'_>>) -> bool {
    matches!(
        (first, second),
        (Some(first), Some(second)) if reservation_exempt(first.provenance, second.provenance)
    )
}

impl<'a> InventoryNode<'a> {
    fn record_claim(&mut self, name: &str, incoming: InventoryClaim<'a>) -> Result<()> {
        let mut alias_conflict: Option<&InventoryClaim<'a>> = None;
        let mut kind_conflict = false;
        for existing in &self.claims {
            if origins_exempt(existing.origin, incoming.origin) {
                continue;
            }
            if existing.spelling != incoming.spelling {
                let existing_companion = existing.origin.is_some_and(|source| source.companion);
                if alias_conflict.is_none()
                    || (existing_companion
                        && !alias_conflict
                            .and_then(|claim| claim.origin)
                            .is_some_and(|source| source.companion))
                {
                    alias_conflict = Some(existing);
                }
            } else if existing.kind != incoming.kind {
                kind_conflict = true;
            }
        }
        if let Some(existing) = alias_conflict {
            let error = miette!(
                "archive path aliases {:?} and {:?} collide in {name:?}",
                existing.spelling,
                incoming.spelling
            );
            return Err(inventory_error(error, existing.origin, incoming.origin));
        }
        if kind_conflict {
            bail!(
                "archive file/directory conflict at {:?} in {name:?}",
                incoming.spelling
            );
        }
        if let Some(existing) = self.claims.iter_mut().find(|existing| {
            existing.spelling == incoming.spelling
                && existing.kind == incoming.kind
                && existing.origin.map(|source| source.provenance)
                    == incoming.origin.map(|source| source.provenance)
        }) {
            if incoming.origin.is_some_and(|source| source.companion)
                && !existing.origin.is_some_and(|source| source.companion)
            {
                existing.origin = incoming.origin;
            }
        } else {
            self.claims.push(incoming);
        }
        Ok(())
    }
}

pub(super) fn validate_inventory<'a>(
    members: impl IntoIterator<Item = (&'a Path, EntryKind)>,
) -> Result<()> {
    validate_inventory_with_origins(members.into_iter().map(|(path, kind)| (path, kind, None)))
}

pub(super) fn validate_inventory_with_origins<'a>(
    members: impl IntoIterator<Item = (&'a Path, EntryKind, Option<ArchiveOrigin<'a>>)>,
) -> Result<()> {
    let mut nodes = HashMap::new();
    for (path, member_kind, origin) in members {
        let name = member_name(path)?;
        // Path::components would discard some raw dot and empty components.
        let mut parts = name.split(['/', std::path::MAIN_SEPARATOR]).peekable();
        let mut parent = 0;
        while let Some(part) = parts.next() {
            let spelling = validate_component(OsStr::new(part))
                .wrap_err_with(|| format!("invalid archive member {name:?}"))?;
            let kind = if parts.peek().is_some() {
                EntryKind::Directory
            } else {
                member_kind
            };

            let key = portable_path_key(spelling);
            let index = nodes.len() + 1;
            let claim = InventoryClaim {
                spelling,
                kind,
                origin,
            };
            parent = match nodes.entry((parent, key)) {
                Entry::Vacant(entry) => {
                    entry
                        .insert(InventoryNode {
                            index,
                            claims: vec![claim],
                        })
                        .index
                },
                Entry::Occupied(mut entry) => {
                    let node = entry.get_mut();
                    node.record_claim(name, claim)?;
                    node.index
                },
            };
        }
    }
    Ok(())
}

fn inventory_error(
    error: miette::Report,
    first: Option<ArchiveOrigin<'_>>,
    second: Option<ArchiveOrigin<'_>>,
) -> miette::Report {
    if let (Some(first), Some(second)) = (first, second) {
        if first.companion || second.companion {
            return error.wrap_err(format!(
                "companion archive collision between `{}` and `{}`",
                first.authored, second.authored
            ));
        }
    }
    error
}

/// Match canonically equivalent spellings under the archive's case-folding policy.
pub(super) fn portable_path_key(spelling: &str) -> String {
    let decomposed: String = spelling.nfd().collect();
    CaseMapper::new().fold_string(&decomposed).nfd().collect()
}

fn member_name(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| miette!("archive member path {path:?} is not valid UTF-8"))
}

#[derive(Clone, Copy, Default)]
struct ClassicLimits {
    entries: u64,
    max_entry_size: u64,
    max_local_offset: u64,
    central_offset: u64,
    central_size: u64,
}

fn check_classic_limits(limits: ClassicLimits) -> Result<()> {
    if limits.entries >= u64::from(u16::MAX) {
        bail!("classic ZIP cannot contain {} entries", limits.entries);
    }
    for (field, value) in [
        ("entry size", limits.max_entry_size),
        ("local header offset", limits.max_local_offset),
        ("central directory offset", limits.central_offset),
        ("central directory size", limits.central_size),
    ] {
        if value > MAX_CLASSIC_VALUE {
            bail!("classic ZIP {field} {value} exceeds {MAX_CLASSIC_VALUE} bytes");
        }
    }
    Ok(())
}

fn sorted_members(entries: &[ArchiveEntry]) -> Result<Vec<(String, &ArchiveEntry)>> {
    validate_inventory(
        entries
            .iter()
            .map(|entry| (entry.name.as_path(), entry.kind())),
    )?;

    let mut members = Vec::with_capacity(entries.len());
    for entry in entries {
        let mut name = member_name(&entry.name)?.replace('\\', "/");
        if entry.kind() == EntryKind::Directory {
            name.push('/');
        }
        if name.len() > usize::from(u16::MAX) {
            bail!(
                "classic ZIP member name {name:?} exceeds {} bytes",
                u16::MAX
            );
        }
        members.push((name, entry));
    }
    members.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    for pair in members.windows(2) {
        if pair[0].0 == pair[1].0 {
            bail!("duplicate archive member {:?}", pair[0].0);
        }
    }
    Ok(members)
}

fn write_zip(writer: impl Write, entries: &[ArchiveEntry]) -> Result<()> {
    let mut limits = ClassicLimits {
        entries: entries.len() as u64,
        ..ClassicLimits::default()
    };
    check_classic_limits(limits)?;
    let members = sorted_members(entries)?;
    limits.central_size = members
        .iter()
        .map(|(name, _)| CENTRAL_HEADER_BYTES + CENTRAL_TIMESTAMP_BYTES + name.len() as u64)
        .sum();
    check_classic_limits(limits)?;
    let mut archive = ZipArchiveWriter::builder()
        .with_capacity(members.len())
        .build(writer);
    let modified = UtcDateTime::from_unix(FIXED_MODIFIED);
    for (name, member) in members {
        limits.max_local_offset = archive.stream_offset();
        let size = match &member.contents {
            ArchiveContents::Directory => archive
                .new_dir(name.as_str())
                .last_modified(modified)
                .unix_permissions(0o040_000 | member.mode)
                .create()
                .into_diagnostic()
                .map(|_| 0),
            ArchiveContents::Bytes(bytes) => write_zip_file(
                &mut archive,
                &name,
                bytes.as_slice(),
                bytes.len() as u64,
                member.mode,
            ),
            ArchiveContents::File(path) => {
                let (file, size) = open_zip_input(path)?;
                write_zip_file(&mut archive, &name, file, size, member.mode)
            },
        }
        .wrap_err_with(|| format!("could not write ZIP member {name:?}"))?;
        limits.max_entry_size = limits.max_entry_size.max(size);
    }
    limits.central_offset = archive.stream_offset();
    check_classic_limits(limits)?;
    archive
        .finish()
        .into_diagnostic()
        .wrap_err("could not finalize ZIP archive")?;
    Ok(())
}

fn open_zip_input(path: &Path) -> Result<(File, u64)> {
    let inspect_error = || format!("could not inspect ZIP input {}", path.display());
    let entry = path
        .symlink_metadata()
        .into_diagnostic()
        .wrap_err_with(inspect_error)?;
    if !entry.is_file() {
        bail!("ZIP input {} is no longer a regular file", path.display());
    }
    let file = File::open(path)
        .into_diagnostic()
        .wrap_err_with(|| format!("could not open ZIP input {}", path.display()))?;
    let opened = file
        .metadata()
        .into_diagnostic()
        .wrap_err_with(inspect_error)?;
    if !opened.is_file() {
        bail!("ZIP input {} is no longer a regular file", path.display());
    }
    Ok((file, opened.len()))
}

fn write_zip_file(
    archive: &mut ZipArchiveWriter<impl Write>,
    name: &str,
    contents: impl Read,
    size: u64,
    mode: u32,
) -> Result<u64> {
    let (mut entry, config) = archive
        .new_file(name)
        .last_modified(UtcDateTime::from_unix(FIXED_MODIFIED))
        .unix_permissions(0o100_000 | mode)
        .start()
        .into_diagnostic()?;
    let max_payload = MAX_CLASSIC_VALUE
        .checked_sub(entry.stream_offset() + CLASSIC_DESCRIPTOR_BYTES)
        .ok_or_else(|| miette!("classic ZIP has no space for another file entry"))?;
    if size > max_payload {
        bail!("file exceeds remaining classic ZIP capacity of {max_payload} bytes");
    }
    // The file may grow after the metadata read. Keep streaming bounded as well.
    let mut payload = config.wrap(&mut entry);
    let size = io::copy(&mut contents.take(max_payload + 1), &mut payload).into_diagnostic()?;
    if size > max_payload {
        bail!("file exceeds remaining classic ZIP capacity of {max_payload} bytes");
    }
    let (_, descriptor) = payload.finish().into_diagnostic()?;
    entry.finish(descriptor).into_diagnostic()?;
    Ok(size)
}

pub(super) fn publish_archive(path: &Path, entries: &[ArchiveEntry]) -> Result<()> {
    publish_zip(
        path,
        |file| write_zip(file, entries),
        |temporary, path| temporary.persist(path).map(drop).map_err(|err| err.error),
    )
}

fn publish_zip(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<()>,
    replace: impl FnOnce(NamedTempFile, &Path) -> io::Result<()>,
) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let parent = parent.unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .into_diagnostic()
        .wrap_err_with(|| format!("could not create archive directory {}", parent.display()))?;
    let mut temporary = NamedTempFile::new_in(parent)
        .into_diagnostic()
        .wrap_err_with(|| format!("could not stage archive {}", path.display()))?;
    write(temporary.as_file_mut())?;
    temporary
        .as_file()
        .sync_all()
        .into_diagnostic()
        .wrap_err_with(|| format!("could not synchronize staged archive {}", path.display()))?;
    replace(temporary, path)
        .into_diagnostic()
        .wrap_err_with(|| format!("could not replace archive {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
