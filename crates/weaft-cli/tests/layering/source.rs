//! Production source files of the workspace crates.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Test helpers that don't carry the `_tests.rs` suffix.
const TEST_HELPERS: [&str; 2] = ["fixtures.rs", "test_support.rs"];

pub(crate) struct SourceFile {
    pub(crate) path: PathBuf,
    /// The module path below the crate root, such as `["capability", "hosts"]`.
    pub(crate) module: Vec<String>,
    pub(crate) text: String,
}

fn is_test_file(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.ends_with("_tests.rs") || TEST_HELPERS.contains(&name))
}

pub(crate) fn production_files(crate_name: &str) -> io::Result<Vec<SourceFile>> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(crate_name)
        .join("src");
    let mut pending = vec![src.clone()];
    let mut files = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension() == Some(OsStr::new("rs")) && !is_test_file(&path) {
                let relative = path.strip_prefix(&src).expect("file lives under src");
                files.push(SourceFile {
                    module: module_path(relative),
                    text: fs::read_to_string(&path)?,
                    path,
                });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn module_path(relative: &Path) -> Vec<String> {
    let mut module: Vec<String> = relative
        .with_extension("")
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect();
    if module.last().is_some_and(|name| name == "mod") {
        module.pop();
    }
    module
}
