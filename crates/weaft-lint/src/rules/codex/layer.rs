//! Reading one instruction layer and charging it against the byte cap.

use crate::config::CodexConfig;
use crate::context::Context;
use crate::file_kind::CODEX_DOCS;
use crate::finding::Finding;
use crate::hosts::CODEX;
use crate::rules::codex::scope::display_path;
use crate::rules::codex::scope::valid_fallbacks;
use crate::rules::codex::{CHAIN_HELP, CHAIN_SIZE, EMITTED_CHAIN_HELP, UNREADABLE_DOC};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// A failed filesystem operation invalidates the environment's entire chain.
pub(crate) struct DocumentError {
    pub(crate) path: PathBuf,
    pub(crate) action: &'static str,
    pub(crate) error: io::Error,
}

impl DocumentError {
    pub(crate) fn finding(self, ctx: &Context, anchor: Option<String>) -> Option<Finding> {
        let path = anchor?;
        let candidate = display_path(&ctx.root, &self.path);
        Some(
            Finding::new(
                UNREADABLE_DOC.rule,
                UNREADABLE_DOC.default,
                path,
                format!(
                    "Cannot {} Codex project document `{candidate}`: {}. Codex drops every project doc for this environment.",
                    self.action, self.error,
                ),
            )
            .for_host(CODEX)
            .with_help("Assumes a trusted project. Codex 0.173.0 drops the entire project instruction chain on a looping symlink probe failure or an unreadable selected doc while budget remains. Check the link target and its permissions."),
        )
    }
}

/// Parse one project layer without discarding a valid sibling setting.
#[derive(Default)]
pub(crate) struct Layer {
    pub(crate) exists: bool,
    pub(crate) settings: CodexConfig,
    pub(crate) problems: Vec<String>,
}

impl Layer {
    /// Emitted config layers must resolve inside the output root.
    pub(crate) fn read(path: &Path, bound: Option<&Path>) -> Self {
        let Some(root) = bound else {
            return Self::read_file(path);
        };
        match path.canonicalize() {
            Ok(path) if path.starts_with(root) => Self::read_file(&path),
            Ok(_) => Self::default(),
            Err(error) => Self::inspect_error(&error),
        }
    }

    /// Unknown project settings belong to Codex and are ignored here.
    pub(crate) fn read_file(path: &Path) -> Self {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_file() => {},
            Ok(_) => return Self::default(),
            Err(error) => return Self::inspect_error(&error),
        }
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => return Self::unreadable("read", &error),
        };
        let (settings, problems) = CodexConfig::project_layer(&bytes);
        Self {
            exists: true,
            settings,
            problems,
        }
    }

    fn inspect_error(error: &io::Error) -> Self {
        if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) {
            Self::default()
        } else {
            Self::unreadable("inspect", error)
        }
    }

    pub(crate) fn unreadable(action: &str, error: &io::Error) -> Self {
        Self {
            problems: vec![format!("Cannot {action} Codex config: {error}")],
            ..Self::default()
        }
    }
}

/// A selected regular project document, with metadata for skips after exhaustion.
pub(crate) struct Candidate {
    pub(crate) path: PathBuf,
    pub(crate) bytes: usize,
    pub(crate) fallback: bool,
}

impl Candidate {
    /// Probe in priority order because even an empty regular file shadows the rest.
    pub(crate) fn pick(
        directory: &Path,
        fallbacks: &[String],
    ) -> Result<Option<Self>, DocumentError> {
        let names = CODEX_DOCS
            .into_iter()
            .map(|(name, _)| (name, false))
            .chain(valid_fallbacks(fallbacks).map(|name| (name, true)));
        for (name, fallback) in names {
            let path = directory.join(name);
            match fs::metadata(&path) {
                Ok(metadata) if metadata.is_file() => {
                    return Ok(Some(Self {
                        path,
                        bytes: usize::try_from(metadata.len()).unwrap_or(usize::MAX),
                        fallback,
                    }));
                },
                Ok(_) => {},
                Err(error) if error.kind() == ErrorKind::NotFound => {},
                Err(error) => {
                    return Err(DocumentError {
                        path,
                        action: "inspect",
                        error,
                    });
                },
            }
        }
        Ok(None)
    }
}

/// Track root-first charging and explain exactly where the budget loses bytes.
pub(crate) struct Budget {
    pub(crate) cap: usize,
    pub(crate) remaining: usize,
    total: usize,
    pub(crate) lost: Vec<String>,
}

impl Budget {
    /// All selected files in a chain share one allowance.
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            cap,
            remaining: cap,
            total: 0,
            lost: Vec::new(),
        }
    }

    /// A truncated whitespace prefix consumes no budget, even when its suffix is lost.
    pub(crate) fn charge(&mut self, file: &Candidate, rel: &str) -> io::Result<()> {
        if self.remaining == 0 {
            if file.bytes != 0 {
                self.total = self.total.saturating_add(file.bytes);
                self.lost.push(format!("skipped `{rel}`"));
            }
            return Ok(());
        }

        let data = fs::read(&file.path)?;
        let read_bytes = self.remaining.min(data.len());
        let loaded = !String::from_utf8_lossy(&data[..read_bytes])
            .trim()
            .is_empty();
        if loaded {
            self.remaining -= read_bytes;
            self.total = self.total.saturating_add(data.len());
        }
        if read_bytes < data.len() && (loaded || !String::from_utf8_lossy(&data).trim().is_empty())
        {
            if !loaded {
                self.total = self.total.saturating_add(data.len());
            }
            self.lost.push(format!("truncated `{rel}`"));
        }
        Ok(())
    }

    /// Report one finding on the endpoint, with all affected project documents.
    pub(crate) fn finding(self, path: String, emitted: bool) -> Option<Finding> {
        (!self.lost.is_empty()).then(|| {
            Finding::new(
                CHAIN_SIZE.rule,
                CHAIN_SIZE.default,
                path,
                format!(
                    "Codex project instructions total {} bytes with a {}-byte limit. Codex {}.",
                    self.total,
                    self.cap,
                    self.lost.join(", "),
                ),
            )
            .for_host(CODEX)
            .with_help(if emitted {
                EMITTED_CHAIN_HELP
            } else {
                CHAIN_HELP
            })
        })
    }
}
