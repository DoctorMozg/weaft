//! The public data of companion discovery and the one error shape a rejected include takes.

use crate::diag::{Diagnostic, WeftError};
use crate::fs::{CompanionFile, NESTED_SKILL_ERROR, project_relative};
use crate::ir::{Artifact, Unit};
use crate::variants::{VariantInventory, markdown};
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct CompanionDiscovery {
    pub variants: VariantInventory<CompanionCandidate>,
    pub findings: Vec<CompanionFinding>,
    pub(crate) include_only_markdown: Vec<CompanionFile>,
}

#[derive(Debug)]
pub struct CompanionCandidate {
    /// Skill-relative authored path.
    pub relative_path: PathBuf,
    /// Project-relative authored path, including the authored name of a symlink.
    pub source_path: PathBuf,
    /// Project-relative path to the owning `SKILL.md`.
    pub owner_source_path: PathBuf,
    pub(crate) file: CompanionFile,
}

impl CompanionCandidate {
    pub fn is_markdown(&self) -> bool {
        markdown(&self.relative_path)
    }

    pub fn read_bytes(&self) -> Result<Vec<u8>, WeftError> {
        self.file.read_bytes()
    }
}

#[derive(Debug)]
pub enum CompanionFinding {
    DynamicInclude { message: String },
    ConditionalInclude { message: String },
    EmptyRender { host: &'static str, message: String },
}

/// Source directory of an authored directory skill.
pub fn directory_root<'a>(unit: Unit<'a>, owner: &'a Artifact) -> Option<&'a Path> {
    unit.directory_skill_root(owner)
}

#[derive(Debug, Clone, thiserror::Error)]
#[error(
    "required template `{authored}` is in a subtree rejected at `{marker}`: {NESTED_SKILL_ERROR}"
)]
pub(crate) struct RejectedCompanionInclude {
    pub(super) authored: PathBuf,
    pub(super) marker: PathBuf,
}

impl RejectedCompanionInclude {
    pub(crate) fn into_template_error(self) -> minijinja::Error {
        minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            "template load rejected by companion discovery",
        )
        .with_source(self)
    }
}

/// Recognize a reached template load from a subtree pruned by the owning skill's probe.
pub fn is_rejected_companion_include(error: &WeftError) -> bool {
    let error: &(dyn std::error::Error + 'static) = error;
    std::iter::successors(error.source(), |cause| cause.source())
        .any(<dyn std::error::Error + 'static>::is::<RejectedCompanionInclude>)
}

impl<T> VariantInventory<T> {
    pub fn diagnostics<'a>(
        &'a self,
        unit: Unit<'a>,
        root: &Path,
        host: Option<&'static str>,
    ) -> impl Iterator<Item = Diagnostic> + 'a {
        let prefix = project_relative(&unit.project.root, root).to_path_buf();
        self.diagnostics_at(prefix, unit.plugin_name(), host)
    }
}
