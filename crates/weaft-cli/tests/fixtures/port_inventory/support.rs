use rawzip::{CompressionMethod, CreatorSystem, ZipArchive};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use weaft_hosts::sourcemap::{SourceMap, fnv1a64_hex, sidecar_path};

pub(crate) fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/port_inventory")
}

pub(crate) struct Fixture {
    scratch: tempfile::TempDir,
    pub(crate) project: PathBuf,
    pub(crate) out: PathBuf,
}

impl Fixture {
    pub(crate) fn new(reverse_copy_order: bool) -> Self {
        let scratch = tempfile::Builder::new()
            .prefix("weaft-port-inventory-")
            .tempdir()
            .unwrap();
        let project = scratch.path().join("source with spaces");
        let out = scratch.path().join("build output");
        let authored = fixture_root().join("project");
        let mut paths = file_paths(&authored);
        if reverse_copy_order {
            paths.reverse();
        }
        for path in paths {
            let target = project.join(&path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(authored.join(path), target).unwrap();
        }
        Self {
            scratch,
            project,
            out,
        }
    }

    pub(crate) fn assert_inventory(&self, host: &str, baseline: &Path) -> Option<SourceMap> {
        let output = self.out.join(host);
        let files = read_files(&output);
        let expected = read_files(&baseline.join("files"));
        assert!(
            files.keys().eq(expected.keys()),
            "{host} file inventory differs\nactual: {:?}\nexpected: {:?}",
            files.keys(),
            expected.keys()
        );
        for (path, bytes) in &files {
            assert!(bytes == &expected[path], "{host}/{path} bytes changed");
            self.assert_no_scratch_path(path, bytes);
        }

        let modes = read_modes(&baseline.join("modes.txt"));
        assert!(modes.keys().eq(files.keys()), "{host} mode inventory");
        #[cfg(unix)]
        assert_disk_modes(&output, &modes);

        let archive = fs::read(self.out.join(format!("{host}.zip"))).unwrap();
        let expected_zip = fs::read(baseline.join("archive.zip")).unwrap();
        assert!(archive == expected_zip, "{host} ZIP bytes changed");
        self.assert_no_scratch_path(host, &archive);
        assert_zip_members(&archive, &files, &modes);

        let actual_map = sidecar_path(&self.out, host);
        let expected_map = baseline.join("sourcemap.json");
        if !expected_map.exists() {
            assert!(
                !actual_map.exists(),
                "{host} unexpectedly emitted a sourcemap"
            );
            return None;
        }

        let json = fs::read_to_string(actual_map).unwrap();
        assert_eq!(
            json,
            fs::read_to_string(expected_map).unwrap(),
            "{host} sourcemap"
        );
        self.assert_no_scratch_path(host, json.as_bytes());
        let map = SourceMap::from_json(&json).unwrap();
        assert_eq!(map.version, 1, "{host} sourcemap version");
        for entry in &map.files {
            assert_eq!(
                entry.fnv1a64,
                fnv1a64_hex(&files[&entry.path]),
                "{host}/{}",
                entry.path
            );
        }
        Some(map)
    }

    fn assert_no_scratch_path(&self, label: &str, bytes: &[u8]) {
        // The unique component survives separator normalization and JSON escaping.
        let marker = self.scratch.path().file_name().unwrap().as_encoded_bytes();
        assert!(
            !bytes.windows(marker.len()).any(|window| window == marker),
            "{label} leaks its scratch path"
        );
    }
}

fn file_paths(root: &Path) -> Vec<String> {
    if !root.try_exists().unwrap() {
        return Vec::new();
    }
    WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| !entry.file_type().is_dir())
        .map(|entry| {
            assert!(
                entry.file_type().is_file(),
                "unexpected entry: {}",
                entry.path().display()
            );
            entry
                .path()
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/")
        })
        .collect()
}

fn read_files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    file_paths(root)
        .into_iter()
        .map(|path| {
            let data = fs::read(root.join(&path)).unwrap();
            (path, data)
        })
        .collect()
}

fn read_modes(path: &Path) -> BTreeMap<String, u32> {
    let contents = fs::read_to_string(path).unwrap();
    contents
        .lines()
        .map(|line| {
            let (mode, name) = line.split_once(' ').unwrap();
            (name.to_owned(), u32::from_str_radix(mode, 8).unwrap())
        })
        .collect()
}

#[cfg(unix)]
fn assert_disk_modes(root: &Path, modes: &BTreeMap<String, u32>) {
    use std::os::unix::fs::PermissionsExt;

    for (path, mode) in modes {
        let actual = fs::metadata(root.join(path)).unwrap().permissions().mode() & 0o7777;
        assert_eq!(
            actual,
            *mode,
            "{} disk permissions",
            root.join(path).display()
        );
    }
}

fn assert_zip_members(
    archive: &[u8],
    files: &BTreeMap<String, Vec<u8>>,
    modes: &BTreeMap<String, u32>,
) {
    let archive = ZipArchive::from_slice(archive).unwrap();
    let mut entries = archive.entries();
    for (path, bytes) in files {
        let entry = entries.next_entry().unwrap().expect("missing ZIP member");
        assert_eq!(
            entry.file_path().as_ref(),
            path.as_bytes(),
            "ZIP member order"
        );
        assert_eq!(
            entry.version_made_by().creator_system(),
            CreatorSystem::UNIX,
            "{path} ZIP creator"
        );
        assert_eq!(
            entry.external_attributes(),
            (0o100_000 | modes[path]) << 16,
            "{path} ZIP attributes"
        );
        assert_eq!(
            entry.compression_method(),
            CompressionMethod::STORE,
            "{path} ZIP compression"
        );
        assert!(
            archive.get_entry(entry.wayfinder()).unwrap().data() == bytes,
            "{path} ZIP payload"
        );
    }
    assert!(
        entries.next_entry().unwrap().is_none(),
        "unexpected ZIP member"
    );
}
