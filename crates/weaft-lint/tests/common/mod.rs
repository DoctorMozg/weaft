//! Isolated repository fixtures shared by the CLI and discovery tests.

use assert_cmd::Command;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A fixture tree removed when its owner is dropped.
pub struct Tree {
    root: PathBuf,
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
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let base = base.canonicalize()?;
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!("weaft-lint-{}-{id}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => return Ok(Self { root }),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {},
                Err(error) => return Err(error),
            }
        }
    }

    /// Write a file, creating its parent directories.
    pub fn file(&self, rel: &str, contents: impl AsRef<[u8]>) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// Create a directory and its parents.
    pub fn dir(&self, rel: &str) {
        fs::create_dir_all(self.root.join(rel)).unwrap();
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
        let link = self.root.join(link_rel);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(self.root.join(target), link).unwrap();
    }

    /// Return the absolute fixture root.
    pub fn path(&self) -> &Path {
        &self.root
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

impl Drop for Tree {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.root));
    }
}
