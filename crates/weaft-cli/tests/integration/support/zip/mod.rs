pub mod files;

use assert_cmd::Command;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

pub fn build(project: &Path, out: &Path, host: &str) -> Command {
    let mut command = crate::support::weaft();
    command
        .args(["build", "--target", host, "--manifest-path"])
        .arg(project)
        .arg("--out")
        .arg(out);
    command
}

pub fn read_stored_zip(path: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    let bytes = fs::read(path).unwrap();
    let end = bytes.len() - 22;
    assert_eq!(&bytes[end..end + 4], b"PK\x05\x06");
    assert_eq!(u16_at(&bytes, end + 4), 0, "EOCD disk");
    assert_eq!(u16_at(&bytes, end + 6), 0, "central directory disk");
    let member_count = u16_at(&bytes, end + 10);
    assert_eq!(u16_at(&bytes, end + 8), member_count, "member counts");
    assert_eq!(u16_at(&bytes, end + 20), 0, "archive comment");
    let mut header = u32_at(&bytes, end + 16);
    assert_eq!(header + u32_at(&bytes, end + 12), end, "central size");
    let mut members = BTreeMap::new();
    for _ in 0..member_count {
        assert_eq!(&bytes[header..header + 4], b"PK\x01\x02");
        let local = u32_at(&bytes, header + 42);
        assert_eq!(&bytes[local..local + 4], b"PK\x03\x04");
        let name_len = u16_at(&bytes, header + 28);
        let name = std::str::from_utf8(&bytes[header + 46..header + 46 + name_len]).unwrap();
        assert_eq!(
            &bytes[local + 30..local + 30 + u16_at(&bytes, local + 26)],
            name.as_bytes(),
            "local name"
        );
        assert_eq!(u16_at(&bytes, header + 10), 0, "compression of {name}");
        let size = u32_at(&bytes, header + 24);
        assert_eq!(u32_at(&bytes, header + 20), size, "size of {name}");
        let data = local + 30 + name_len + u16_at(&bytes, local + 28);
        let contents = if name.ends_with('/') {
            assert_eq!(size, 0, "directory payload of {name}");
            None
        } else {
            Some(bytes[data..data + size].to_vec())
        };
        assert!(
            members.insert(name.to_owned(), contents).is_none(),
            "duplicate member {name}"
        );
        header += 46 + name_len + u16_at(&bytes, header + 30) + u16_at(&bytes, header + 32);
    }
    assert_eq!(header, end, "central directory ends at the classic EOCD");
    members
}

fn u16_at(bytes: &[u8], offset: usize) -> usize {
    usize::from(u16::from_le_bytes(
        bytes[offset..offset + 2].try_into().unwrap(),
    ))
}

fn u32_at(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

pub fn zip_external_modes(bytes: &[u8]) -> BTreeMap<String, u32> {
    let u16_at =
        |offset| u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap()) as usize;
    let u32_at = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let end = bytes.len() - 22;
    let mut header = u32_at(end + 16) as usize;
    let mut modes = BTreeMap::new();
    for _ in 0..u16_at(end + 10) {
        assert_eq!(&bytes[header..header + 4], b"PK\x01\x02");
        assert_eq!(bytes[header + 5], 3, "Unix creator");
        let name_len = u16_at(header + 28);
        let name = std::str::from_utf8(&bytes[header + 46..header + 46 + name_len]).unwrap();
        assert!(
            modes
                .insert(name.to_owned(), u32_at(header + 38) >> 16)
                .is_none()
        );
        header += 46 + name_len + u16_at(header + 30) + u16_at(header + 32);
    }
    assert_eq!(header, end);
    modes
}
