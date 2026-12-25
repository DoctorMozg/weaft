//! Which archive members exist and whether their names can coexist on every platform.

use icu_casemap::CaseMapper;
use miette::{Result, WrapErr, bail, miette};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ffi::OsStr;
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryKind {
    File,
    Directory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileOrigin {
    Local,
    Shared,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClaimProvenance<'a> {
    pub plugin: Option<&'a str>,
    pub origin: FileOrigin,
    pub reserved: bool,
}

impl<'a> ClaimProvenance<'a> {
    pub(crate) fn local(plugin: Option<&'a str>) -> Self {
        Self {
            plugin,
            origin: FileOrigin::Local,
            reserved: false,
        }
    }
}

pub(crate) fn reservation_exempt(a: ClaimProvenance<'_>, b: ClaimProvenance<'_>) -> bool {
    a.reserved
        && b.reserved
        && a.plugin.is_some()
        && a.plugin == b.plugin
        && (a.origin == FileOrigin::Shared || b.origin == FileOrigin::Shared)
}

pub(crate) fn validate_component(name: &OsStr) -> Result<&str> {
    let text = name
        .to_str()
        .ok_or_else(|| miette!("archive path component {name:?} is not valid UTF-8"))?;
    if text.is_empty()
        || text.ends_with(['.', ' '])
        || text.chars().any(|ch| {
            ch <= '\u{1f}' || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        || is_windows_device(text)
    {
        bail!("invalid archive path component {text:?}");
    }
    Ok(text)
}

fn is_windows_device(name: &str) -> bool {
    let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || matches!(
        stem.strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT")),
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

struct InventoryClaim<'a> {
    spelling: &'a str,
    kind: EntryKind,
    origin: Option<ArchiveOrigin<'a>>,
}

struct InventoryNode<'a> {
    index: usize,
    claims: Vec<InventoryClaim<'a>>,
}

#[derive(Clone, Copy)]
pub(crate) struct ArchiveOrigin<'a> {
    pub authored: &'a str,
    pub companion: bool,
    pub provenance: ClaimProvenance<'a>,
}

fn origins_exempt(first: Option<ArchiveOrigin<'_>>, second: Option<ArchiveOrigin<'_>>) -> bool {
    matches!(
        (first, second),
        (Some(first), Some(second)) if reservation_exempt(first.provenance, second.provenance)
    )
}

impl<'a> InventoryNode<'a> {
    fn record_claim(&mut self, name: &str, incoming: InventoryClaim<'a>) -> Result<()> {
        let mut alias_conflict: Option<&InventoryClaim<'a>> = None;
        let mut kind_conflict = false;
        for existing in &self.claims {
            if origins_exempt(existing.origin, incoming.origin) {
                continue;
            }
            if existing.spelling != incoming.spelling {
                let existing_companion = existing.origin.is_some_and(|source| source.companion);
                if alias_conflict.is_none()
                    || (existing_companion
                        && !alias_conflict
                            .and_then(|claim| claim.origin)
                            .is_some_and(|source| source.companion))
                {
                    alias_conflict = Some(existing);
                }
            } else if existing.kind != incoming.kind {
                kind_conflict = true;
            }
        }
        if let Some(existing) = alias_conflict {
            let error = miette!(
                "archive path aliases {:?} and {:?} collide in {name:?}",
                existing.spelling,
                incoming.spelling
            );
            return Err(inventory_error(error, existing.origin, incoming.origin));
        }
        if kind_conflict {
            bail!(
                "archive file/directory conflict at {:?} in {name:?}",
                incoming.spelling
            );
        }
        if let Some(existing) = self.claims.iter_mut().find(|existing| {
            existing.spelling == incoming.spelling
                && existing.kind == incoming.kind
                && existing.origin.map(|source| source.provenance)
                    == incoming.origin.map(|source| source.provenance)
        }) {
            if incoming.origin.is_some_and(|source| source.companion)
                && !existing.origin.is_some_and(|source| source.companion)
            {
                existing.origin = incoming.origin;
            }
        } else {
            self.claims.push(incoming);
        }
        Ok(())
    }
}

pub(crate) fn validate_inventory<'a>(
    members: impl IntoIterator<Item = (&'a Path, EntryKind)>,
) -> Result<()> {
    validate_inventory_with_origins(members.into_iter().map(|(path, kind)| (path, kind, None)))
}

pub(crate) fn validate_inventory_with_origins<'a>(
    members: impl IntoIterator<Item = (&'a Path, EntryKind, Option<ArchiveOrigin<'a>>)>,
) -> Result<()> {
    let mut nodes = HashMap::new();
    for (path, member_kind, origin) in members {
        let name = member_name(path)?;
        // Path::components would discard some raw dot and empty components.
        let mut parts = name.split(['/', std::path::MAIN_SEPARATOR]).peekable();
        let mut parent = 0;
        while let Some(part) = parts.next() {
            let spelling = validate_component(OsStr::new(part))
                .wrap_err_with(|| format!("invalid archive member {name:?}"))?;
            let kind = if parts.peek().is_some() {
                EntryKind::Directory
            } else {
                member_kind
            };

            let key = portable_path_key(spelling);
            let index = nodes.len() + 1;
            let claim = InventoryClaim {
                spelling,
                kind,
                origin,
            };
            parent = match nodes.entry((parent, key)) {
                Entry::Vacant(entry) => {
                    entry
                        .insert(InventoryNode {
                            index,
                            claims: vec![claim],
                        })
                        .index
                },
                Entry::Occupied(mut entry) => {
                    let node = entry.get_mut();
                    node.record_claim(name, claim)?;
                    node.index
                },
            };
        }
    }
    Ok(())
}

fn inventory_error(
    error: miette::Report,
    first: Option<ArchiveOrigin<'_>>,
    second: Option<ArchiveOrigin<'_>>,
) -> miette::Report {
    if let (Some(first), Some(second)) = (first, second) {
        if first.companion || second.companion {
            return error.wrap_err(format!(
                "companion archive collision between `{}` and `{}`",
                first.authored, second.authored
            ));
        }
    }
    error
}

/// Match canonically equivalent spellings under the archive's case-folding policy.
pub(crate) fn portable_path_key(spelling: &str) -> String {
    let decomposed: String = spelling.nfd().collect();
    CaseMapper::new().fold_string(&decomposed).nfd().collect()
}

pub(super) fn member_name(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| miette!("archive member path {path:?} is not valid UTF-8"))
}

#[cfg(test)]
#[path = "inventory_tests.rs"]
mod tests;
