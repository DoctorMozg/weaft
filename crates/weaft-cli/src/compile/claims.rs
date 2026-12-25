//! The files a compile claims in its destination, with who claimed them.

use super::pipeline::CompileOutput;
use crate::output::archive::inventory::ClaimProvenance;
use crate::paths::{filesystem_member_path, normalize_separators};
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;

/// Normalize a relative path for gate comparisons: `/` separators, collapsing `.` and empty
/// segments (so `a//b` and `./a/b` normalize to `a/b`).
pub(super) fn gate_path(path: &Path) -> String {
    normalize_separators(path)
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".")
        .collect::<Vec<_>>()
        .join("/")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ClaimKind {
    File,
    Merged,
    Asset,
    ReferenceRole,
}

impl ClaimKind {
    pub(super) fn emitted(merge: bool, reference_role: bool) -> Self {
        if merge {
            Self::Merged
        } else if reference_role {
            Self::ReferenceRole
        } else {
            Self::File
        }
    }
}

pub(crate) struct Claim<'a> {
    pub path: &'a Path,
    pub(super) plugin: Option<&'a str>,
    pub(crate) authored: Option<&'a str>,
    pub(super) kind: ClaimKind,
    pub(crate) companion: bool,
    pub(crate) provenance: ClaimProvenance<'a>,
}

impl Claim<'_> {
    pub(super) fn destination_path(&self) -> String {
        if self.kind == ClaimKind::Asset || self.companion {
            filesystem_member_path(self.path)
        } else {
            gate_path(self.path)
        }
    }
}

impl CompileOutput {
    pub(crate) fn claims(&self) -> impl Iterator<Item = Claim<'_>> {
        let references = self.host.has_reference_roles();
        let is_role =
            move |plugin: Option<&str>, source: Option<&weaft_hosts::sourcemap::SourceEntry>| {
                references
                    && plugin.is_some()
                    && source.is_some_and(|s| s.kind == ArtifactKind::Subagent.serde_name())
            };
        self.specs
            .iter()
            .map(move |item| Claim {
                path: &item.spec.relative_path,
                plugin: item.spec.plugin.as_deref(),
                authored: item
                    .source
                    .as_ref()
                    .map(|source| source.source_path.as_str()),
                kind: ClaimKind::emitted(
                    item.spec.merge,
                    is_role(item.spec.plugin.as_deref(), item.source.as_ref()),
                ),
                companion: false,
                provenance: ClaimProvenance::local(item.spec.plugin.as_deref()),
            })
            .chain(self.unrendered.iter().map(move |item| {
                Claim {
                    path: &item.path,
                    plugin: item.plugin.as_deref(),
                    authored: item
                        .source
                        .as_ref()
                        .map(|source| source.source_path.as_str()),
                    kind: ClaimKind::emitted(
                        false,
                        is_role(item.plugin.as_deref(), item.source.as_ref()),
                    ),
                    companion: false,
                    provenance: ClaimProvenance::local(item.plugin.as_deref()),
                }
            }))
            .chain(self.assets.iter().map(|item| Claim {
                path: &item.dest,
                plugin: item.plugin.as_deref(),
                authored: Some(&item.source_path),
                kind: ClaimKind::Asset,
                companion: false,
                provenance: ClaimProvenance::local(item.plugin.as_deref()),
            }))
            .chain(self.companions.iter().map(|item| Claim {
                path: &item.path,
                plugin: item.plugin.as_deref(),
                authored: Some(&item.source.source_path),
                kind: ClaimKind::File,
                companion: true,
                provenance: ClaimProvenance {
                    plugin: item.plugin.as_deref(),
                    origin: item.origin,
                    reserved: item.reserved,
                },
            }))
    }
}
