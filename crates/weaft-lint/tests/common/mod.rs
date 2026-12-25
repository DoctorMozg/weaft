//! Isolated repository fixtures shared by the CLI and discovery tests.

use assert_cmd::Command;
use std::fs;
use std::io;
use std::path::Path;
use tempfile::TempDir;

/// A fixture tree removed when its owner is dropped.
pub struct Tree {
    dir: TempDir,
}

impl Tree {
    /// Create a fresh tree even when tests run concurrently.
    pub fn new() -> Self {
        let base = std::env::temp_dir();
        Self::new_in(&base)
            .unwrap_or_else(|error| panic!("create fixture under {}: {error}", base.display()))
    }

    /// Create a fresh tree under a caller-selected base.
    pub fn new_in(base: &Path) -> io::Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("weaft-lint-")
            .tempdir_in(base.canonicalize()?)?;
        Ok(Self { dir })
    }

    /// Write a file, creating its parent directories.
    pub fn file(&self, rel: &str, contents: impl AsRef<[u8]>) {
        let path = self.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// Create a directory and its parents.
    pub fn dir(&self, rel: &str) {
        fs::create_dir_all(self.path().join(rel)).unwrap();
    }

    /// Mark the named directory as a normal checkout.
    pub fn git_dir(&self, rel: &str) {
        self.dir(&format!("{rel}/.git"));
    }

    /// Mark the named directory as a worktree.
    pub fn git_file(&self, rel: &str) {
        self.file(&format!("{rel}/.git"), "gitdir: ../worktree-git\n");
    }

    /// Install a link. Relative targets start at the fixture root.
    #[cfg(unix)]
    pub fn symlink(&self, link_rel: &str, target: impl AsRef<Path>) {
        let link = self.path().join(link_rel);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(self.path().join(target), link).unwrap();
    }

    /// Return the absolute fixture root.
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Run the CLI from the fixture root.
    pub fn cmd(&self) -> Command {
        let Some(executable) = option_env!("CARGO_BIN_EXE_weaft-lint") else {
            panic!("Tree::cmd requires a Cargo integration test");
        };
        let mut command = Command::new(executable);
        command.current_dir(self.path());
        command
    }
}
