use super::{
    ArchiveContents, ArchiveEntry, ClassicLimits, EntryKind, check_classic_limits, publish_zip,
    validate_component, validate_inventory, write_zip,
};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

#[test]
fn archive_reservation_exemption_keeps_all_claimants() {
    use super::{ArchiveOrigin, validate_inventory_with_origins};
    use crate::commands::gate::ClaimProvenance;
    use crate::commands::pipeline::FileOrigin::{Local, Shared};

    let local = ArchiveOrigin {
        authored: "plugins/p/shared/local.md",
        companion: true,
        provenance: ClaimProvenance {
            plugin: Some("p"),
            origin: Local,
            reserved: true,
        },
    };
    let shared = ArchiveOrigin {
        authored: "resources/common/shared.md",
        companion: true,
        provenance: ClaimProvenance {
            origin: Shared,
            ..local.provenance
        },
    };
    let selected = ArchiveOrigin {
        authored: "plugins/q/shared/selected.md",
        companion: true,
        provenance: ClaimProvenance {
            plugin: Some("q"),
            origin: Local,
            reserved: false,
        },
    };
    for (local_name, shared_name, selected_name, message) in [
        (
            "plugins/p/shared/Notes.md",
            "plugins/p/shared/notes.md",
            "plugins/p/shared/NOTES.md",
            "archive path aliases",
        ),
        (
            "plugins/p/shared/node.md",
            "plugins/p/shared/node.md/nested.md",
            "plugins/p/shared/node.md",
            "archive file/directory conflict",
        ),
    ] {
        let left = (Path::new(local_name), EntryKind::File, Some(local));
        let right = (Path::new(shared_name), EntryKind::File, Some(shared));
        let third = (Path::new(selected_name), EntryKind::File, Some(selected));
        for [a, b] in [[left, right], [right, left]] {
            validate_inventory_with_origins([a, b]).unwrap();
            let error = validate_inventory_with_origins([a, b, third]).unwrap_err();
            let report = format!("{error:#}");
            assert!(report.contains(message), "{report}");
        }
    }
}

#[test]
fn raw_names_reject_traversal_windows_invalid_names_and_tree_conflicts() {
    for name in [r"a\b", "a:b", "NUL.txt", "trailing.", "trailing "] {
        let error = validate_component(OsStr::new(name)).unwrap_err();
        assert_eq!(
            format!("{error:#}"),
            format!("invalid archive path component {name:?}"),
        );
    }
    for (name, message) in [
        (
            "../x",
            r#"invalid archive member "../x": invalid archive path component "..""#,
        ),
        (
            "/x",
            r#"invalid archive member "/x": invalid archive path component """#,
        ),
    ] {
        let error = validate_inventory([(Path::new(name), EntryKind::File)]).unwrap_err();
        assert_eq!(format!("{error:#}"), message);
    }
    for (pair, message) in [
        (
            ["a", "a/b"],
            r#"archive file/directory conflict at "a" in "a/b""#,
        ),
        (
            ["a/b", "a"],
            r#"archive file/directory conflict at "a" in "a""#,
        ),
    ] {
        let error =
            validate_inventory(pair.map(|name| (Path::new(name), EntryKind::File))).unwrap_err();
        assert_eq!(format!("{error:#}"), message);
    }
}

#[cfg(unix)]
#[test]
fn raw_component_requires_valid_utf8() {
    use std::os::unix::ffi::OsStrExt;

    let invalid = OsStr::from_bytes(b"broken-\xff");
    assert!(validate_component(invalid).is_err());
    assert!(validate_inventory([(Path::new(invalid), EntryKind::File)]).is_err());
}

#[test]
fn canonical_caseless_sibling_aliases_reject_both_spellings_together() {
    for (one, two) in [
        ("café", "cafe\u{301}"),
        ("Straße", "STRASSE"),
        ("\u{16ea0}", "\u{16ebb}"),
    ] {
        assert_eq!(validate_component(OsStr::new(one)).unwrap(), one);
        assert_eq!(validate_component(OsStr::new(two)).unwrap(), two);
        let a = Path::new(one);
        let b = Path::new(two);
        assert!(
            validate_inventory([(a, EntryKind::File)]).is_ok(),
            "{one:?}"
        );
        assert!(
            validate_inventory([(b, EntryKind::File)]).is_ok(),
            "{two:?}"
        );
        assert!(
            validate_inventory([(a, EntryKind::File), (b, EntryKind::File)]).is_err(),
            "{one:?} and {two:?}"
        );
    }
    assert!(
        validate_inventory([
            (Path::new("one/café"), EntryKind::File),
            (Path::new("two/cafe\u{301}"), EntryKind::File),
        ])
        .is_ok()
    );
}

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
    assert!(
        write_zip(
            Vec::new(),
            &[entry("note.txt", b"one"), entry("note.txt", b"two")],
        )
        .is_err()
    );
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

fn entry(name: &str, contents: &[u8]) -> ArchiveEntry {
    ArchiveEntry {
        name: name.into(),
        contents: ArchiveContents::Bytes(contents.to_vec()),
        mode: 0o644,
    }
}

#[test]
fn zip_uses_the_sorted_fixed_metadata_classic_stored_profile() {
    let mut bytes = Vec::new();
    write_zip(
        &mut bytes,
        &[
            entry("note.txt", b"zip-payload"),
            ArchiveEntry {
                name: "empty".into(),
                contents: ArchiveContents::Directory,
                mode: 0o755,
            },
            entry("café.bin", &[0, 255]),
        ],
    )
    .unwrap();

    let end = bytes.len() - 22;
    assert_eq!(&bytes[end..end + 4], b"PK\x05\x06");
    assert_eq!(&bytes[end + 4..end + 12], [0, 0, 0, 0, 3, 0, 3, 0]);
    assert_eq!(u16_at(&bytes, end + 20), 0);
    let offset = u32_at(&bytes, end + 16) as usize;
    assert_eq!(u32_at(&bytes, end + 12) as usize, end - offset);

    let mut central = offset;
    for (name, mode, payload) in [
        ("café.bin", 0o100_644, [0, 255].as_slice()),
        ("empty/", 0o040_755, &[]),
        ("note.txt", 0o100_644, b"zip-payload"),
    ] {
        central = assert_member(&bytes, central, name, mode, payload);
    }
    assert_eq!(central, end, "EOCD follows the central records directly");
}

fn assert_member(bytes: &[u8], offset: usize, name: &str, mode: u32, payload: &[u8]) -> usize {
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

    let local = &bytes[u32_at(central, 42) as usize..];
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
    offset + 46 + name_len + extra_len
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
                write_zip(writer, &[entry("note.txt", b"zip-payload")])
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
        |temporary| write_zip(temporary, &[entry("note.txt", b"new bytes")]),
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
    write_zip(&mut previous, &[entry("note.txt", b"previous payload")]).unwrap();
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
