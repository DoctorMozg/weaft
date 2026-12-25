//! What the companion stages share: what they work on and what discovery hands to planning.

use crate::compile::mode::HostRun;
use crate::compile::stage::roles::RoleReport;
use crate::compile::state::Built;
use std::path::PathBuf;
use weaft_core::companions::CompanionCandidate;
use weaft_core::variants::VariantInventory;

/// What a companion stage reads and writes: the compile's run, its output and its role findings.
pub(in crate::compile) struct CompanionCx<'s, 'a> {
    pub(in crate::compile) run: &'s HostRun<'a>,
    pub(in crate::compile) built: &'s mut Built,
    pub(in crate::compile) roles: &'s mut RoleReport,
}

/// How far companion discovery goes for one artifact.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CompanionPreparation {
    Reserve,
    Render,
    Validate,
}

pub(super) struct PreparedCompanions {
    pub(super) skill_dir: Option<PathBuf>,
    pub(super) variants: VariantInventory<CompanionCandidate>,
}
