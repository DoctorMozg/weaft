//! One candidate file and the collection built from its reads.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::boundary::{
    checkout_boundary, contained_regular_file, link_to_regular_file, native_evidence_target,
    skipped_read_reason,
};
use crate::context::CheckedFile;
use crate::discovery::{Discovered, Discovery, Entry};
use crate::error::ToolError;
use crate::file_kind::FileKind;

/// Native inventory and I/O errors whose handling depends on the selected hosts.
pub struct Collection {
    pub files: Vec<CheckedFile>,
    pub failures: Vec<FileFailure>,
    pub skipped: Vec<(String, &'static str)>,
    pub discovery: Discovery,
}

/// Keep the installed spelling and discovery entry until the host selection is known.
pub struct FileFailure {
    pub abs: PathBuf,
    pub rel: String,
    pub entry: Option<&'static Entry>,
    pub regular: bool,
    pub error: ToolError,
}

/// A unique path and its discovery entry, ready to be read.
pub(super) struct Candidate {
    pub(super) abs: PathBuf,
    pub(super) layout: Option<Discovered>,
    pub(super) input: InputFile,
    pub(super) relative_utf8: bool,
    pub(super) local: bool,
    pub(super) legacy_prompt: bool,
}

impl Candidate {
    pub(super) fn select_layout(
        &mut self,
        rel: &str,
        discovery: &Discovery,
        hosts: Option<&[&str]>,
    ) -> Option<bool> {
        let explicit = matches!(self.input, InputFile::Explicit);
        if self.layout.as_ref().is_some_and(|layout| !layout.automatic) {
            return Some(false);
        }
        let found = self
            .layout
            .take()
            .or_else(|| self.local.then(|| discovery.classify(rel)).flatten());
        if let Some(found) = found.filter(|found| found.automatic) {
            if hosts.is_some_and(|hosts| {
                !hosts
                    .iter()
                    .any(|host| discovery.reads_native_layout(host, found.entry, rel))
            }) {
                return explicit.then_some(false);
            }
            self.layout = Some(found);
            self.legacy_prompt = explicit;
            return Some(!explicit);
        }
        explicit.then_some(false)
    }

    pub(super) fn checked(self, rel: String, contents: String) -> CheckedFile {
        let entry = self.layout.map(|layout| layout.entry);
        let kind = entry.map_or(FileKind::Prompt, |entry| entry.kind);
        let reported_kind = if self.legacy_prompt {
            FileKind::Prompt
        } else {
            kind
        };
        CheckedFile {
            rel,
            abs: self.abs,
            kind,
            reported_kind,
            entry,
            contents,
            frontmatter: None,
        }
    }

    pub(super) fn failure(self, rel: String, regular: bool, error: ToolError) -> FileFailure {
        FileFailure {
            abs: self.abs,
            rel,
            entry: self.layout.map(|layout| layout.entry),
            regular,
            error,
        }
    }
}

impl Collection {
    pub(super) fn skip_foreign_marketplace(
        &mut self,
        root: &Path,
        candidate: &Candidate,
        rel: &str,
        hosts: Option<&[&str]>,
    ) -> bool {
        if !candidate.local || !candidate.relative_utf8 {
            return false;
        }
        let Some((_, entry)) = self.discovery.local_marketplace(rel) else {
            return false;
        };
        let target = candidate
            .abs
            .parent()
            .and_then(|parent| checkout_boundary(root, parent).ok().flatten())
            .and_then(|checkout| native_evidence_target(checkout, &candidate.abs));
        if target.is_none_or(|(_, same_checkout)| same_checkout) {
            return false;
        }
        if hosts.is_none_or(|hosts| entry.primary.is_some_and(|host| hosts.contains(&host))) {
            self.skipped.push((
                rel.to_owned(),
                "marketplace index points outside its checkout",
            ));
        }
        true
    }

    pub(super) fn inspect_link(
        &mut self,
        root: &Path,
        candidate: &Candidate,
        rel: &str,
        automatic: bool,
    ) -> bool {
        let regular = if automatic {
            contained_regular_file(root, &candidate.abs)
        } else {
            link_to_regular_file(&candidate.abs)
        };
        match regular {
            Ok(regular) => regular,
            Err(error) if automatic => {
                self.skipped
                    .push((rel.to_owned(), skipped_read_reason(&error)));
                false
            },
            Err(error) => {
                self.failures.push(FileFailure {
                    abs: candidate.abs.clone(),
                    rel: rel.to_owned(),
                    entry: candidate.layout.as_ref().map(|layout| layout.entry),
                    regular: false,
                    error: ToolError::io("inspect file link", &candidate.abs, &error),
                });
                false
            },
        }
    }

    pub(super) fn record_read(
        &mut self,
        rel: String,
        candidate: Candidate,
        read: io::Result<String>,
        automatic: bool,
    ) -> Result<(), ToolError> {
        match read {
            Ok(contents) => self.files.push(candidate.checked(rel, contents)),
            Err(error) if automatic => {
                self.skipped.push((rel, skipped_read_reason(&error)));
            },
            Err(error) => {
                let diagnostic = ToolError::io("read file", &candidate.abs, &error);
                if error.kind() == ErrorKind::InvalidData {
                    return Err(diagnostic);
                }
                self.failures.push(candidate.failure(rel, true, diagnostic));
            },
        }
        Ok(())
    }
}

/// Explicit files bypass pruning, while walked links need a target check.
#[derive(Clone, Copy)]
pub(super) enum InputFile {
    Explicit,
    WalkedRegular,
    WalkedLink,
}
