//! The merge stage and the output members it produces.

use super::fence::join_sections;
use crate::paths::normalize_separators;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::File;
use std::path::PathBuf;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::fs;
use weaft_core::pipeline::emit::EmittedSpec;
use weaft_hosts::budget::{Budget, BudgetSeverity, BudgetUnit};
use weaft_hosts::rules;
use weaft_hosts::sourcemap::SourceEntry;

/// An emitted spec with its optional source (None for generated manifests/indexes, alignment A10)
/// and the budget assigned to its output path.
pub(crate) struct TaggedSpec {
    pub(crate) spec: EmittedSpec,
    pub(crate) budget: Option<Budget>,
    pub(crate) host_id: &'static str,
    pub(crate) source: Option<SourceEntry>,
}

/// Metadata shared by directory builds, host ZIPs, preview, source maps and embedded lint.
pub(crate) struct Member {
    pub contents: Vec<u8>,
    pub sources: Vec<SourceEntry>,
    pub mode: u32,
    pub kind: MemberKind,
}

pub(crate) enum MemberKind {
    Artifact,
    Companion {
        plugin: Option<String>,
        icon: bool,
        stream_source: Option<PathBuf>,
    },
    // Keep legacy inputs streaming for ZIPs and source-less in the sidecar.
    LegacyAsset(PathBuf),
}

impl Member {
    pub(crate) fn asset(source: PathBuf, mode: u32) -> Self {
        Self {
            contents: Vec::new(),
            sources: Vec::new(),
            mode,
            kind: MemberKind::LegacyAsset(source),
        }
    }

    pub(crate) fn bytes(&self) -> miette::Result<Cow<'_, [u8]>> {
        match &self.kind {
            MemberKind::LegacyAsset(path)
            | MemberKind::Companion {
                stream_source: Some(path),
                ..
            } => Ok(Cow::Owned(fs::read_bytes(path)?)),
            _ => Ok(Cow::Borrowed(&self.contents)),
        }
    }

    /// Open the source without loading it, so a caller can fail before it writes anything.
    pub(crate) fn check_readable(&self) -> miette::Result<()> {
        if let MemberKind::LegacyAsset(path)
        | MemberKind::Companion {
            stream_source: Some(path),
            ..
        } = &self.kind
        {
            File::open(path).map_err(|source| WeftError::Read {
                path: path.clone(),
                source,
            })?;
        }
        Ok(())
    }
}

/// The merge stage: deterministic concatenation plus hard-byte enforcement.
///
/// It is the only place that sees the merged bytes together with core's budget data, so
/// ADR-0005's hard-byte check lives here, not in core. Each item carries its own `Option<Budget>`
/// and host id, so the stage never re-enters the capability matrix.
///
/// 1. Specs with `merge == true` sharing a path concatenate with a single `\n`; plugin-tagged
///    sections follow the untagged ones in per-plugin fences ([`join_sections`]). `merge == false`
///    specs are last-wins on their path and never fenced.
/// 2. Contents and path keys are normalized (`\r\n` → `\n`, `\` → `/`) so the output is
///    byte-identical across authoring platforms (C-DETERMINISM).
/// 3. After merging, each path's hard-byte budget is checked against its final size. An overflow
///    is a blocking error naming the host and warning of silent truncation; the file is still
///    produced.
pub(crate) fn merge_and_check(
    items: Vec<TaggedSpec>,
) -> (BTreeMap<PathBuf, Member>, Vec<Diagnostic>) {
    // Group on the normalized forward-slash path string so two specs that differ only in
    // separator style still merge into one entry. Insertion order is preserved within a path so
    // sections concatenate in emit order; the final BTreeMap re-sorts paths deterministically.
    let mut merged: BTreeMap<String, PendingFile> = BTreeMap::new();
    let mut path_meta: BTreeMap<String, (Option<Budget>, &'static str)> = BTreeMap::new();

    for TaggedSpec {
        spec,
        budget,
        host_id,
        source,
    } in items
    {
        let key = normalize_separators(&spec.relative_path);

        // All specs sharing a merged path come from the same (host, kind) cell, so they carry the
        // same budget; record the first non-None budget seen for this path for the byte check.
        path_meta
            .entry(key.clone())
            .and_modify(|meta| {
                if meta.0.is_none() {
                    *meta = (budget, host_id);
                }
            })
            .or_insert((budget, host_id));

        match merged.get_mut(&key) {
            Some(file) if spec.merge => {
                file.sections.push((spec.plugin, spec.contents));
                if let Some(source) = source {
                    file.sources.push(source);
                }
            },
            _ => {
                let file = PendingFile {
                    sections: vec![(spec.plugin, spec.contents)],
                    sources: source.into_iter().collect(),
                    merge: spec.merge,
                };
                merged.insert(key, file);
            },
        }
    }

    let mut diags = Vec::new();
    let out = merged
        .into_iter()
        .map(|(key, file)| {
            let (joined, sources) = file.finish();
            let contents = normalize_newlines(&joined);
            if let Some((Some(budget), host_id)) = path_meta.get(&key) {
                check_hard_bytes(budget, contents.len(), &key, host_id, &mut diags);
            }
            (
                PathBuf::from(key),
                Member {
                    contents: contents.into_bytes(),
                    sources,
                    mode: 0o644,
                    kind: MemberKind::Artifact,
                },
            )
        })
        .collect();

    (out, diags)
}

/// One output path while its sections are collected.
struct PendingFile {
    sections: Vec<(Option<String>, String)>,
    sources: Vec<SourceEntry>,
    merge: bool,
}

impl PendingFile {
    /// The joined text and its sources. Fences are added here, before the byte check, so they
    /// count against a host's cap; a non-merged file keeps its one (last-wins) section verbatim.
    fn finish(mut self) -> (String, Vec<SourceEntry>) {
        let text = if self.merge {
            join_sections(self.sections)
        } else {
            self.sections
                .pop()
                .map(|(_, text)| text)
                .unwrap_or_default()
        };
        (text, self.sources)
    }
}

/// Emit a blocking hard-byte diagnostic if a final merged file exceeds a `Bytes` + `Hard` budget.
/// `check_bytes` returns `None` for non-byte budgets, so soft/token budgets are silently skipped
/// here (they are enforced by core's lint on the rendered body instead).
pub(crate) fn check_hard_bytes(
    budget: &Budget,
    final_len: usize,
    path: &str,
    host_id: &str,
    diags: &mut Vec<Diagnostic>,
) {
    if budget.unit != BudgetUnit::Bytes || budget.severity != BudgetSeverity::Hard {
        return;
    }
    let Some(violation) = budget.check_bytes(final_len) else {
        return;
    };
    diags.push(
        Diagnostic::error(
            &rules::WLB003,
            format!(
                "{path} is {} bytes — {} bytes over the {}-byte limit for host `{host_id}`, \
                 which truncates silently past {} bytes",
                violation.actual, violation.over_by, violation.limit, violation.limit
            ),
        )
        .with_help(format!(
            "trim the merged output: `{host_id}` silently truncates this file past {} bytes ({})",
            violation.limit, violation.source
        ))
        .with_location(path),
    );
}

/// Normalize line endings to `\n` (C-DETERMINISM): a CRLF-bearing body emits with LF only, so
/// output does not depend on the authoring platform.
fn normalize_newlines(contents: &str) -> String {
    contents.replace("\r\n", "\n")
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;
