//! End-to-end checks for host archives.

mod archive_contents;
mod collision_preserves_archive;

use predicates::prelude::*;

use std::fs;

use std::path::Path;

use std::time::{Duration, UNIX_EPOCH};

use crate::support::Scratch;
use crate::support::zip::files::{inventory, materialize, write};

use crate::support::weaft;
use crate::support::zip::{build, example, read_stored_zip};

fn regular_files(path: &Path) -> crate::support::zip::files::Inventory {
    let mut entries = inventory(path);
    entries.retain(|_, contents| contents.is_some());
    entries
}

struct BuildFixture {
    _scratch: Scratch,
    project: std::path::PathBuf,
    out: std::path::PathBuf,
    archive: std::path::PathBuf,
    before: Vec<u8>,
    host: &'static str,
}

impl BuildFixture {
    fn new(host: &'static str, source: &Path) -> Self {
        let scratch = Scratch::new();
        let project = scratch.join("project");
        let out = scratch.join("out");
        materialize(&project, &inventory(source));
        build(&project, &out, host).arg("--zip").assert().success();
        let archive = out.join(format!("{host}.zip"));
        let before = fs::read(&archive).unwrap();
        Self {
            _scratch: scratch,
            project,
            out,
            archive,
            before,
            host,
        }
    }

    fn command(&self) -> assert_cmd::Command {
        let mut command = build(&self.project, &self.out, self.host);
        command.arg("--zip");
        command
    }

    fn assert_preserved(&self) {
        assert_eq!(fs::read(&self.archive).unwrap(), self.before);
    }

    fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        write(&self.project.join(name), contents);
    }
}

struct CompanionMember {
    relative: &'static str,
    authored: &'static [u8],
    emitted: &'static [u8],
    mode: u32,
}

#[cfg(unix)]
fn assert_directory_modes_after_overwrite(
    project: &Path,
    output: &Path,
    host_dir: &Path,
    members: &[CompanionMember],
) {
    use std::os::unix::fs::PermissionsExt;

    let assert_mode = |path: &Path, expected| {
        let metadata =
            fs::metadata(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        assert_eq!(
            metadata.permissions().mode() & 0o777,
            expected,
            "{}",
            path.display()
        );
    };
    for member in members {
        let path = host_dir.join("skills/scripts").join(member.relative);
        assert_mode(&path, member.mode);
        fs::set_permissions(path, fs::Permissions::from_mode(member.mode ^ 0o111)).unwrap();
    }
    build(project, output, "claude-code").assert().success();
    for member in members {
        let path = host_dir.join("skills/scripts").join(member.relative);
        assert_mode(&path, member.mode);
    }
}

fn zip_external_modes(bytes: &[u8]) -> std::collections::BTreeMap<String, u32> {
    let u16_at =
        |offset| u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap()) as usize;
    let u32_at = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let end = bytes.len() - 22;
    let mut header = u32_at(end + 16) as usize;
    let mut modes = std::collections::BTreeMap::new();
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
