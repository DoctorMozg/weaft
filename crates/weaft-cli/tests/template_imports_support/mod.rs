//! Temp projects and a `weaft` runner shared by the template-imports suites.

pub mod mozg;

use assert_cmd::Command;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use tempfile::TempDir;

pub struct Fixture {
    dir: TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        Self {
            dir: TempDir::new().expect("create a temp project root"),
        }
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn write(&self, rel: &str, text: &str) {
        let path = self.root().join(rel);
        fs::create_dir_all(path.parent().unwrap())
            .unwrap_or_else(|error| panic!("create parent of {rel}: {error}"));
        fs::write(&path, text).unwrap_or_else(|error| panic!("write {rel}: {error}"));
    }
}

/// Runs `weaft <args> --manifest-path <root>` from `root`.
pub fn weaft(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_weaft"))
        .current_dir(root)
        .env("NO_COLOR", "1")
        .args(args)
        .arg("--manifest-path")
        .arg(root)
        .output()
        .expect("run the weaft binary")
}

/// Every file under `root`, keyed by its `/`-separated relative path.
pub fn tree(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort();
    files
}

fn collect(root: &Path, dir: &Path, files: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display()))
    {
        let path: PathBuf = entry.unwrap().path();
        if path.is_dir() {
            collect(root, &path, files);
        } else {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            files.push((rel, fs::read(&path).unwrap()));
        }
    }
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Stderr with miette's wrapping and box drawing collapsed, for matching whole messages.
pub fn flat_stderr(output: &Output) -> String {
    stderr(output)
        .replace(['│', '×', '╰', '─', '▶', '├'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
