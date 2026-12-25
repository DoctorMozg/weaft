//! Deterministic classic ZIP archives, published atomically.

pub(crate) mod inventory;

use self::inventory::{EntryKind, member_name, validate_inventory};

use miette::{IntoDiagnostic, Result, WrapErr, bail, miette};
use rawzip::ZipArchiveWriter;
use rawzip::time::UtcDateTime;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

const FIXED_MODIFIED: i64 = 315_532_800;
const MAX_CLASSIC_VALUE: u64 = u32::MAX as u64 - 1;
const CENTRAL_HEADER_BYTES: u64 = 46;
const CENTRAL_TIMESTAMP_BYTES: u64 = 9;
const CLASSIC_DESCRIPTOR_BYTES: u64 = 16;

pub(crate) struct ArchiveEntry {
    name: PathBuf,
    contents: ArchiveContents,
    mode: u32,
}

enum ArchiveContents {
    Bytes(Vec<u8>),
    File(PathBuf),
    Directory,
}

impl ArchiveEntry {
    pub(crate) fn bytes(name: PathBuf, contents: Vec<u8>) -> Self {
        Self {
            name,
            contents: ArchiveContents::Bytes(contents),
            mode: 0o644,
        }
    }

    pub(crate) fn file(name: PathBuf, source: PathBuf) -> Self {
        Self {
            name,
            contents: ArchiveContents::File(source),
            mode: 0o644,
        }
    }

    pub(crate) fn directory(name: PathBuf) -> Self {
        Self {
            name,
            contents: ArchiveContents::Directory,
            mode: 0o755,
        }
    }

    pub(crate) fn with_mode(mut self, mode: u32) -> Self {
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

pub(crate) fn publish_archive(path: &Path, entries: &[ArchiveEntry]) -> Result<()> {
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
#[path = "mod_tests.rs"]
mod tests;
