//! What one host compile produces: emitted specs, planned copies and the inventories the gates read.

use super::merge::TaggedSpec;
use super::withhold::withholds_target;
use crate::output::archive::inventory::FileOrigin;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::resolve::Placement;
use weaft_hosts::budget::Budget;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::sourcemap::{SourceEntry, SourceMapOmitted};
use weaft_targets::InlineArtifact;

/// A host compile stopped by `error`, with the findings retained before it (ADR-0030 D6).
#[derive(Debug)]
pub(crate) struct CompileFailure {
    pub diags: Vec<Diagnostic>,
    pub error: miette::Report,
    pub(crate) param_errors: Vec<miette::Report>,
}

impl CompileFailure {
    /// Whether a retained finding already withholds the host, so `error` joins the report and
    /// later hosts still build (ADR-0031 D4).
    pub(crate) fn withholds(&self) -> bool {
        withholds_target(&self.diags)
    }
}

/// One planned skill-asset copy: `dest` is relative to `dist/<host>/`.
#[derive(Debug, Clone)]
pub(crate) struct AssetCopy {
    pub plugin: Option<String>,
    pub source: PathBuf,
    pub dest: PathBuf,
    pub source_path: String,
    pub mode: u32,
}

pub(crate) struct Unrendered {
    pub plugin: Option<String>,
    pub path: PathBuf,
    pub source: Option<SourceEntry>,
}

pub(crate) struct Companion {
    pub path: PathBuf,
    pub plugin: Option<String>,
    pub source: SourceEntry,
    pub bytes: Option<Vec<u8>>,
    pub stream_source: Option<PathBuf>,
    pub mode: u32,
    pub budget: Option<Budget>,
    pub icon: bool,
    pub origin: FileOrigin,
    pub reserved: bool,
}

pub(crate) const DECLARED_PACKAGE_FILE_KIND: &str = "declared-package-file";

/// One target's compile result: the emitted specs, planned asset copies, package metadata inputs,
/// gate inventory and diagnostics.
pub(crate) struct CompileOutput {
    pub is_collection: bool,
    pub host: &'static HostCapabilities,
    pub specs: Vec<TaggedSpec>,
    pub diags: Vec<Diagnostic>,
    pub(crate) dependency_role_diags: Vec<Diagnostic>,
    pub assets: Vec<AssetCopy>,
    pub inline: BTreeMap<String, Vec<InlineArtifact>>,
    pub package_paths: BTreeMap<String, Vec<PathBuf>>,
    pub(crate) unrendered: Vec<Unrendered>,
    pub(crate) companions: Vec<Companion>,
    pub(crate) omitted: Vec<SourceMapOmitted>,
    pub(crate) incomplete_companion_roots: Vec<String>,
    pub entries: Vec<GateEntry>,
}

pub(crate) struct TokenInventory {
    pub output: CompileOutput,
    pub gates: RoleGates,
    pub parameter_errors: BTreeMap<usize, miette::Report>,
    pub errors: Vec<miette::Report>,
}

/// One resolved artifact entry recorded for the collision gate (every unit, every artifact that
/// targets the host).
pub(crate) struct GateEntry {
    pub plugin: Option<String>,
    pub kind: ArtifactKind,
    pub name: String,
    pub placement: Placement,
}

#[derive(Default)]
pub(crate) struct RoleGates {
    pub(crate) host_blocked: bool,
    pub(crate) packages: BTreeSet<String>,
}

impl RoleGates {
    pub(crate) fn block_package(&mut self, name: &str) {
        self.packages.insert(name.to_owned());
    }
}
