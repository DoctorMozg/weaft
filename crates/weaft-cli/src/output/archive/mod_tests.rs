use super::{
    ArchiveContents, ArchiveEntry, ClassicLimits, EntryKind, MAX_CLASSIC_VALUE,
    check_classic_limits, plan_zip, publish_zip, validate_inventory, write_zip, write_zip_file,
};
use rawzip::ZipArchiveWriter;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

#[test]
fn inventory_allows_exact_repeats_but_a_zip_cannot_contain_them() {
    let file = Path::new("note.txt");
    let directory = Path::new("empty");
    assert!(
        validate_inventory([
            (file, EntryKind::File),
            (file, EntryKind::File),
            (directory, EntryKind::Directory),
            (directory, EntryKind::Directory),
        ])
        .is_ok()
    );
    assert!(validate_inventory([(file, EntryKind::File), (file, EntryKind::Directory)]).is_err());
    assert!(plan_zip(&[entry("note.txt", b"one"), entry("note.txt", b"two")]).is_err());
}

#[test]
fn classic_limits_reserve_zip64_markers() {
    let counts = [65_534, 65_535, 65_536];
    let sizes = [0xffff_fffe, 0xffff_ffff, 0x1_0000_0000];
    for (field, values) in [counts, sizes, sizes, sizes, sizes].into_iter().enumerate() {
        for (index, value) in values.into_iter().enumerate() {
            let mut limits = ClassicLimits {
                entries: 0,
                max_entry_size: 0,
                max_local_offset: 0,
                central_offset: 0,
                central_size: 0,
            };
            let fields = [
                &mut limits.entries,
                &mut limits.max_entry_size,
                &mut limits.max_local_offset,
                &mut limits.central_offset,
                &mut limits.central_size,
            ];
            *fields[field] = value;
            assert_eq!(
                check_classic_limits(limits).is_ok(),
                index == 0,
                "limit field {field}, value {value:#x}",
            );
        }
    }
}

#[test]
fn aggregate_local_records_reserve_the_zip64_offset_marker() {
    for (kind, name, overhead) in [
        (EntryKind::Directory, "empty/", 36),
        (EntryKind::File, "empty", 51),
    ] {
        for extra in 0..=1 {
            let mut limits = ClassicLimits::default();
            // A one-byte name, a local header and a descriptor take 47 bytes.
            limits
                .add_member(
                    "a",
                    EntryKind::File,
                    MAX_CLASSIC_VALUE - 47 - overhead + extra,
                )
                .unwrap();
            let result = limits.add_member(name, kind, 0);
            assert_eq!(limits.central_offset, MAX_CLASSIC_VALUE + extra);
            assert_eq!(result.is_ok(), extra == 0);
        }
    }
}

#[test]
fn final_member_names_count_utf8_bytes_and_directory_slash() {
    let name = "é".repeat(32_767);
    let file = entry(&format!("{name}a"), b"");
    let directory = ArchiveEntry::directory(name.into());
    assert!(plan_zip(&[file]).is_ok());
    assert!(plan_zip(&[directory]).is_ok());
    for entry in [
        entry(&"é".repeat(32_768), b""),
        ArchiveEntry::directory(format!("{}a", "é".repeat(32_767)).into()),
    ] {
        let entries = [entry];
        let error = plan_zip(&entries).err().unwrap();
        assert!(error.to_string().contains("exceeds 65535 bytes"));
    }
}

#[test]
fn streaming_still_rejects_growth_past_the_classic_limit() {
    // Start near the limit so only a few real bytes reach rawzip.
    let mut bytes = Vec::new();
    let mut writer = ZipArchiveWriter::builder()
        .with_offset(MAX_CLASSIC_VALUE - 49)
        .build(&mut bytes);
    let result = write_zip_file(&mut writer, "a", &b"123"[..], 2, 0o644);
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("capacity of 2 bytes")
    );
    assert_eq!(&bytes[31..], b"123");
}

fn entry(name: &str, contents: &[u8]) -> ArchiveEntry {
    ArchiveEntry {
        name: name.into(),
        contents: ArchiveContents::Bytes(contents.to_vec()),
        mode: 0o644,
    }
}

#[test]
fn zip_uses_the_sorted_fixed_metadata_classic_stored_profile() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("note.txt");
    fs::write(&source, b"zip-payload").unwrap();
    let entries = [
        ArchiveEntry::file("note.txt".into(), source),
        ArchiveEntry::directory("empty".into()),
        entry("data/.café.bin", &[0, 255]),
        entry("empty-file", b""),
    ];
    let plan = plan_zip(&entries).unwrap();
    let limits = plan.limits;
    let mut bytes = Vec::new();
    write_zip(&mut bytes, plan).unwrap();

    let end = bytes.len() - 22;
    assert_eq!(&bytes[end..end + 4], b"PK\x05\x06");
    assert_eq!(&bytes[end + 4..end + 12], [0, 0, 0, 0, 4, 0, 4, 0]);
    assert_eq!(limits.entries, u64::from(u16_at(&bytes, end + 10)));
    assert_eq!(u16_at(&bytes, end + 20), 0);
    let offset = u32_at(&bytes, end + 16) as usize;
    assert_eq!(limits.central_offset, offset as u64);
    assert_eq!(limits.central_size, u64::from(u32_at(&bytes, end + 12)));
    assert_eq!(u32_at(&bytes, end + 12) as usize, end - offset);

    let mut central = offset;
    let mut local = 0;
    for (name, mode, payload) in [
        ("data/.café.bin", 0o100_644, [0, 255].as_slice()),
        ("empty-file", 0o100_644, &[]),
        ("empty/", 0o040_755, &[]),
        ("note.txt", 0o100_644, b"zip-payload"),
    ] {
        assert_eq!(u32_at(&bytes, central + 42) as usize, local, "{name}");
        if name == "note.txt" {
            assert_eq!(limits.max_local_offset, local as u64);
            assert_eq!(limits.max_entry_size, payload.len() as u64);
        }
        (central, local) = assert_member(&bytes, central, name, mode, payload);
    }
    assert_eq!(
        local, offset,
        "central directory follows the local records directly"
    );
    assert_eq!(central, end, "EOCD follows the central records directly");
}

fn assert_member(
    bytes: &[u8],
    offset: usize,
    name: &str,
    mode: u32,
    payload: &[u8],
) -> (usize, usize) {
    let central = &bytes[offset..];
    assert_eq!(&central[..4], b"PK\x01\x02");
    assert_eq!(central[5], 3, "Unix creator");
    assert_eq!(u16_at(central, 10), 0, "Stored method");
    assert_eq!(u16_at(central, 12), 0, "DOS time");
    assert_eq!(u16_at(central, 14), 0x0021, "DOS date");
    assert_eq!(u32_at(central, 20) as usize, payload.len());
    assert_eq!(u32_at(central, 24) as usize, payload.len());
    let name_len = usize::from(u16_at(central, 28));
    assert_eq!(&central[46..46 + name_len], name.as_bytes());
    let attributes = u32_at(central, 38);
    assert_eq!(attributes >> 16, mode, "{name} Unix mode");
    assert_eq!(
        attributes & 0x10 != 0,
        name.ends_with('/'),
        "DOS directory bit"
    );
    assert_eq!(u16_at(central, 32), 0, "member comment length");
    assert_eq!(u16_at(central, 34), 0, "starting disk");
    let extra_len = usize::from(u16_at(central, 30));
    let extras = &central[46 + name_len..46 + name_len + extra_len];
    assert_eq!(extras.len(), 9, "exactly one central extra");
    assert_eq!(&extras[..5], [0x55, 0x54, 5, 0, 1]);
    assert_eq!(&extras[5..], 315_532_800_u32.to_le_bytes());

    let local_offset = u32_at(central, 42) as usize;
    let local = &bytes[local_offset..];
    assert_eq!(&local[..4], b"PK\x03\x04");
    assert_eq!(u16_at(local, 8), 0, "Stored method");
    assert_eq!(u16_at(local, 10), 0, "DOS time");
    assert_eq!(u16_at(local, 12), 0x0021, "DOS date");
    assert_eq!(usize::from(u16_at(local, 26)), name_len);
    assert_eq!(u16_at(local, 28), 0, "no local extras");
    assert_eq!(&local[30..30 + name_len], name.as_bytes());
    assert_eq!(
        &local[30 + name_len..30 + name_len + payload.len()],
        payload
    );
    if !name.is_ascii() {
        assert_ne!(u16_at(central, 8) & (1 << 11), 0, "central UTF-8 flag");
        assert_ne!(u16_at(local, 6) & (1 << 11), 0, "local UTF-8 flag");
    }
    let mut local_end = 30 + name_len + payload.len();
    let has_descriptor = !name.ends_with('/');
    assert_eq!(u16_at(local, 6) & 8 != 0, has_descriptor);
    if has_descriptor {
        let descriptor = &local[local_end..local_end + 16];
        assert_eq!(&descriptor[..4], b"PK\x07\x08");
        assert_eq!(u32_at(descriptor, 4), u32_at(central, 16));
        assert_eq!(u32_at(descriptor, 8) as usize, payload.len());
        assert_eq!(u32_at(descriptor, 12) as usize, payload.len());
        local_end += descriptor.len();
    }
    (offset + 46 + name_len + extra_len, local_offset + local_end)
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

struct FailOnBytes<'a> {
    inner: &'a mut fs::File,
    marker: &'a [u8],
    matched: usize,
    triggered: &'a mut bool,
}

impl Write for FailOnBytes<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for &byte in bytes {
            if byte == self.marker[self.matched] {
                self.matched += 1;
                if self.matched == self.marker.len() {
                    *self.triggered = true;
                    return Err(io::Error::other("injected archive write failure"));
                }
            } else {
                self.matched = usize::from(byte == self.marker[0]);
            }
        }
        self.inner.write_all(bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[test]
fn payload_and_central_directory_failures_keep_the_previous_archive() {
    for marker in [b"zip-payload".as_slice(), b"PK\x01\x02"] {
        let scratch = tempfile::tempdir().unwrap();
        let destination = scratch.path().join("host.zip");
        let previous = seed_archive(&destination);
        let mut triggered = false;
        let result = publish_zip(
            &destination,
            |temporary| {
                let writer = FailOnBytes {
                    inner: temporary,
                    marker,
                    matched: 0,
                    triggered: &mut triggered,
                };
                write_zip(writer, plan_zip(&[entry("note.txt", b"zip-payload")])?)
            },
            |_, _| panic!("replacement called after a write failure"),
        );

        assert!(triggered, "injection did not reach {marker:?}");
        assert!(result.is_err(), "write failure for {marker:?}");
        assert_previous_archive(&destination, &previous);
    }
}

#[test]
fn failed_atomic_replacement_keeps_the_previous_archive() {
    let scratch = tempfile::tempdir().unwrap();
    let destination = scratch.path().join("host.zip");
    let previous = seed_archive(&destination);
    let mut reached_replacement = false;
    let result = publish_zip(
        &destination,
        |temporary| write_zip(temporary, plan_zip(&[entry("note.txt", b"new bytes")])?),
        |temporary, path| {
            reached_replacement = true;
            assert_eq!(path, destination);
            let bytes = fs::read(temporary.path()).unwrap();
            assert_eq!(&bytes[bytes.len() - 22..bytes.len() - 18], b"PK\x05\x06");
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        },
    );

    assert!(reached_replacement);
    assert!(result.is_err());
    assert_previous_archive(&destination, &previous);
}

fn seed_archive(destination: &Path) -> Vec<u8> {
    let mut previous = Vec::new();
    let entries = [entry("note.txt", b"previous payload")];
    write_zip(&mut previous, plan_zip(&entries).unwrap()).unwrap();
    fs::write(destination, &previous).unwrap();
    previous
}

fn assert_previous_archive(destination: &Path, previous: &[u8]) {
    assert_eq!(fs::read(destination).unwrap(), previous);
    assert_eq!(
        fs::read_dir(destination.parent().unwrap()).unwrap().count(),
        1
    );
}
