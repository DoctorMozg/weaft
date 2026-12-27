//! Static inventory of a local Claude plugin before component selection.

mod git;
mod reference;

pub(super) use reference::{ReadmeLinkRewrite, references, rewrite_readme_links};

use miette::{IntoDiagnostic, Result, WrapErr, bail};
use std::fmt;
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Default)]
pub(super) struct Inventory {
    pub files: Vec<Input>,
    pub omissions: Vec<Omission>,
}

#[derive(Debug)]
pub(super) struct Input {
    pub path: PathBuf,
    pub executable: bool,
    pub mode_evidence: ModeEvidence,
}

#[derive(Debug)]
pub(super) struct Omission {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Reference {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub literal: String,
    pub source_target: Option<PathBuf>,
    pub expected_output: Option<PathBuf>,
    pub actual_output: Option<PathBuf>,
    pub status: ReferenceStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReferenceStatus {
    Verified,
    Missing,
    Relocated,
    Dynamic,
    Escapes,
}

#[derive(Debug)]
pub(super) enum ModeEvidence {
    GitIndex {
        executable: bool,
        checkout: Option<bool>,
    },
    Checkout {
        executable: Option<bool>,
        index: &'static str,
    },
}

impl fmt::Display for ModeEvidence {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::GitIndex {
                executable,
                checkout,
            } => {
                write!(
                    out,
                    "Git index mode {:06o}",
                    if executable { 0o100_755 } else { 0o100_644 }
                )?;
                if let Some(mode) = checkout {
                    if mode != executable {
                        write!(out, " conflicts with checkout execute intent ({mode})")?;
                    }
                } else {
                    write!(out, " (checkout execute intent unavailable)")?;
                }
                Ok(())
            },
            Self::Checkout { executable, index } => match executable {
                Some(mode) => write!(out, "checkout execute intent ({mode}); {index}"),
                None => write!(
                    out,
                    "execute intent unavailable, defaulted to non-executable; {index}"
                ),
            },
        }
    }
}

pub(super) fn inventory(root: &Path) -> Result<Inventory> {
    let resolved = source_root(root)?;
    let root = resolved.as_path();

    let mut walk = WalkDir::new(root)
        .follow_root_links(false)
        .follow_links(false)
        .min_depth(1)
        .into_iter();
    let index = git::Index::read(root);
    let mut result = Inventory::default();
    while let Some(entry) = walk.next() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                result.omit(
                    relative(root, error.path().unwrap_or(root)),
                    error.to_string(),
                );
                continue;
            },
        };
        let path = relative(root, entry.path());
        let kind = entry.file_type();
        if kind.is_symlink() {
            result.omit(path, "symbolic link");
        } else if let Some(reason) = excluded(&path) {
            if kind.is_dir() {
                walk.skip_current_dir();
            }
            result.omit(path, reason);
        } else if kind.is_file() {
            match File::open(entry.path()).and_then(|file| file.metadata()) {
                Ok(metadata) if metadata.is_file() => {
                    let checkout = checkout_executable(&metadata);
                    let (executable, mode_evidence) = index.mode(&path, checkout);
                    result.files.push(Input {
                        path,
                        executable,
                        mode_evidence,
                    });
                },
                Ok(_) => result.omit(path, "input changed to a non-regular file"),
                Err(error) => result.omit(path, format!("could not read input: {error}")),
            }
        } else if !kind.is_dir() {
            result.omit(path, "non-regular input");
        }
    }
    result
        .files
        .sort_by(|left, right| left.path.cmp(&right.path));
    result
        .omissions
        .sort_by(|left, right| left.path.cmp(&right.path));
    Ok(result)
}

fn source_root(root: &Path) -> Result<PathBuf> {
    let root = root.components().as_path();
    let metadata = root
        .symlink_metadata()
        .into_diagnostic()
        .wrap_err_with(|| format!("could not inspect plugin source {}", root.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        bail!("plugin source {} must be a real directory", root.display());
    }
    root.canonicalize()
        .into_diagnostic()
        .wrap_err_with(|| format!("could not resolve plugin source {}", root.display()))
}

impl Inventory {
    fn omit(&mut self, path: PathBuf, reason: impl Into<String>) {
        self.omissions.push(Omission {
            path,
            reason: reason.into(),
        });
    }
}

fn relative(root: &Path, path: &Path) -> PathBuf {
    let path = path
        .strip_prefix(root)
        .expect("walker paths are under the source root");
    if path.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        path.to_path_buf()
    }
}

fn excluded(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    match name.as_str() {
        ".git" | ".hg" | ".svn" | ".gitignore" | ".gitattributes" | ".gitmodules" | ".hgignore" => {
            Some("version control data")
        },
        ".ds_store" | "thumbs.db" | ".env" | ".envrc" | ".direnv" | ".mz" | ".weaft"
        | "node_modules" | ".venv" | "__pycache__" => Some("local configuration or generated data"),
        "settings.local.json" if path.parent()?.file_name()?.eq_ignore_ascii_case(".claude") => {
            Some("local Claude settings")
        },
        ".env.example" | ".env.sample" | ".env.template" => None,
        name if name.starts_with(".env.") => Some("local environment configuration"),
        _ => None,
    }
}

fn checkout_executable(metadata: &Metadata) -> Option<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

#[cfg(test)]
#[path = "inventory_tests.rs"]
mod tests;
