//! The class-relative paths and canonical identities that variant spelling is checked against.

use crate::fs::{CompanionFile, project_relative};
use crate::variants::{VariantFamily, markdown, variant_claim};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use weaft_hosts::variants::{has_variant_marker, variant_path};

#[derive(Debug)]
pub(super) struct VariantMember {
    pub(super) relative: PathBuf,
    pub(super) target: PathBuf,
    pub(super) marked: bool,
}

/// The checked class-relative paths and canonical identities admitted by the project's units.
#[derive(Debug, Default)]
pub(super) struct VariantScope {
    pub(super) members: BTreeMap<PathBuf, VariantMember>,
    pub(super) marked_targets: BTreeMap<PathBuf, BTreeSet<PathBuf>>,
    pub(super) rendered: BTreeMap<PathBuf, VariantFamily<PathBuf>>,
}

impl VariantScope {
    pub(super) fn admit(
        &mut self,
        file: &CompanionFile,
        class_root: &Path,
        skill: bool,
        require_utf8: bool,
    ) {
        let relative = project_relative(class_root, &file.authored);
        let renderable = if skill {
            markdown(relative)
        } else {
            crate::plugin::files::renders_markdown(relative)
                || variant_path(relative).is_ok_and(|variant| {
                    variant.is_some_and(|(logical, _)| {
                        crate::plugin::files::renders_markdown(&logical)
                    })
                })
        };
        self.admit_relative(file, class_root, relative, (require_utf8, renderable));
    }

    pub(super) fn admit_relative(
        &mut self,
        file: &CompanionFile,
        class_root: &Path,
        relative: &Path,
        (require_utf8, renderable): (bool, bool),
    ) {
        let marked = relative.iter().any(has_variant_marker);
        let claim = variant_claim(relative, renderable);
        // A malformed spelling makes no claim on the file it points to (ADR-0024 determination 4).
        if marked && claim.is_ok() {
            self.marked_targets
                .entry(file.target.clone())
                .or_default()
                .insert(class_root.to_path_buf());
        }
        if require_utf8 && relative.to_str().is_none() {
            return;
        }
        if let Some(claim) = claim.ok().filter(|_| renderable) {
            let (logical, host) = claim.map_or_else(
                || (relative.to_path_buf(), None),
                |(logical, host)| (logical, Some(host)),
            );
            self.rendered
                .entry(class_root.join(logical))
                .or_default()
                .entry(host)
                .or_insert_with(|| file.authored.clone());
        }
        self.members.insert(
            file.authored.clone(),
            VariantMember {
                relative: relative.to_path_buf(),
                target: file.target.clone(),
                marked,
            },
        );
    }
}
