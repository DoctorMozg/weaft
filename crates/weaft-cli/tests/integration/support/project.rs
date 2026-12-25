use assert_cmd::Command;
use std::ffi::OsStr;
use std::fs;
use std::ops::Deref;
use std::path::Path;
use tempfile::TempDir;

/// A scratch directory that is removed when it is dropped.
pub struct Scratch {
    dir: TempDir,
}

impl Scratch {
    pub fn new() -> Self {
        Self::tagged("scratch")
    }

    /// Like `new`, with `tag` in the directory name to tell failing runs apart.
    pub fn tagged(tag: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix(&format!("weaft-it-{tag}-"))
            .tempdir()
            .expect("create a scratch directory");
        Self { dir }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Write a file, creating its parent directories.
    pub fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap())
            .unwrap_or_else(|error| panic!("create parent of {relative}: {error}"));
        fs::write(&path, contents).unwrap_or_else(|error| panic!("write {relative}: {error}"));
    }
}

// Lets a scratch directory stand in for its root path: `scratch.join(..)`, `&scratch` as a `&Path`.
impl Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        self.path()
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

impl AsRef<OsStr> for Scratch {
    fn as_ref(&self) -> &OsStr {
        self.path().as_os_str()
    }
}

/// The one way the suites start the `weaft` binary.
pub fn weaft() -> Command {
    Command::new(env!("CARGO_BIN_EXE_weaft"))
}
