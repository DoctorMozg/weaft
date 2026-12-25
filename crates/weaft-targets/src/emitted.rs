//! Files a backend produces, before the build layer merges and writes them.

use weaft_hosts::sourcemap::SourceEntry;

/// A file produced by a target backend.
#[derive(Debug, Clone)]
pub struct EmittedFile {
    /// Path relative to `dist/<target-id>/`.
    pub relative_path: std::path::PathBuf,
    pub contents: Vec<u8>,
    /// If true, contents from multiple artifacts sharing this path are concatenated
    /// (used for the single-file `AGENTS.md` target). Binary/unique files set false.
    pub concatenate: bool,
    /// The plugin that owns this file in a collection; `None` for flat and project-level files.
    pub plugin: Option<String>,
}

impl EmittedFile {
    pub fn text(path: impl Into<std::path::PathBuf>, contents: String) -> Self {
        Self {
            relative_path: path.into(),
            contents: contents.into_bytes(),
            concatenate: false,
            plugin: None,
        }
    }

    pub fn section(path: impl Into<std::path::PathBuf>, contents: String) -> Self {
        Self {
            relative_path: path.into(),
            contents: contents.into_bytes(),
            concatenate: true,
            plugin: None,
        }
    }
}

/// An emitted file and the source that must follow it through post-processing.
#[derive(Debug)]
pub struct ArtifactEmission {
    pub file: EmittedFile,
    pub source: SourceEntry,
}
