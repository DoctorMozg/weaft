//! The cached snapshot of every accepted source walk, and the queries hosts ask of it.

use super::types::RejectedCompanionInclude;
use super::variant_scope::{VariantMember, VariantScope};
use crate::diag::WeftError;
use crate::fs::{CompanionWalk, companion_files, project_relative};
use crate::ir::Project;
use crate::variants::{VariantFamily, variant_for_host};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weaft_hosts::variants::{has_variant_marker, variant_path};

#[derive(Debug, Default)]
pub(super) struct SourceSnapshot {
    pub(super) scope: VariantScope,
    pub(super) skills: BTreeMap<PathBuf, Result<CompanionWalk, WeftError>>,
    literal_markdown: BTreeSet<PathBuf>,
}

#[derive(Debug)]
pub(super) struct ProbeScope {
    pub(super) root: PathBuf,
    pub(super) scope: VariantScope,
    /// Only the diagnostic probe over pruned subtrees may follow includes inside them.
    pub(super) allow_rejected_includes: bool,
}

/// A snapshot of accepted source walks, shared across hosts and render environments.
#[derive(Debug, Clone)]
pub struct SourceDiscovery {
    pub(super) snapshot: Arc<SourceSnapshot>,
    pub(super) probe: Option<Arc<ProbeScope>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TemplateSelection<'a> {
    Ordinary,
    Missing,
    Selected(&'a Path),
}

#[cfg(test)]
thread_local! {
    /// Walks started on this thread, so tests can pin how often a command rediscovers sources.
    pub(crate) static DISCOVERIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl SourceDiscovery {
    pub fn new(project: &Project) -> Self {
        #[cfg(test)]
        DISCOVERIES.with(|count| count.set(count.get() + 1));
        let mut snapshot = SourceSnapshot::default();
        if let Some(collection) = &project.collection {
            for resource in &collection.shared_resources {
                for file in &resource.members {
                    let relative = project_relative(&resource.root, &file.authored);
                    let logical = Path::new(crate::shared_resources::DESTINATION).join(relative);
                    snapshot
                        .scope
                        .admit_relative(file, &resource.root, &logical, (false, false));
                }
            }
        }
        for unit in project.units() {
            if let Some(plugin) = unit.plugin {
                snapshot.literal_markdown.extend(
                    plugin
                        .manifest
                        .literal_markdown
                        .iter()
                        .map(|path| plugin.dir.join(path)),
                );
                for file in &plugin.root_files.members {
                    snapshot.scope.admit(file, unit.source_dir(), false, false);
                }
            }
            for root in unit
                .skills()
                .filter_map(|owner| unit.directory_skill_root(owner))
            {
                let mut walk = companion_files(unit.source_dir(), root);
                if let Ok(walk) = &mut walk {
                    if let Some(plugin) = unit.plugin {
                        let keep = |file: &crate::fs::CompanionFile| {
                            !plugin.root_files.declares_source(&file.authored)
                        };
                        walk.inventory.files.retain(keep);
                        walk.inventory.rejected.pruned_files.retain(keep);
                    }
                    if walk.errors.is_empty() {
                        for file in &walk.inventory.files {
                            snapshot.scope.admit(file, root, true, false);
                        }
                    }
                }
                snapshot.skills.insert(root.to_path_buf(), walk);
            }
        }
        Self {
            snapshot: snapshot.into(),
            probe: None,
        }
    }

    pub(crate) fn is_literal_markdown(&self, authored: &Path) -> bool {
        self.snapshot.literal_markdown.contains(authored)
    }

    pub(super) fn member(&self, authored: &Path) -> Option<&VariantMember> {
        if let Some(probe) = &self.probe {
            if authored.starts_with(&probe.root) {
                return probe.scope.members.get(authored);
            }
        }
        self.snapshot.scope.members.get(authored)
    }

    pub(crate) fn is_variant(&self, authored: &Path, target: &Path) -> bool {
        self.has_variant_claim(target) || self.member(authored).is_some_and(|file| file.marked)
    }

    pub(super) fn rejected_marker(&self, authored: &Path, target: &Path) -> Option<&Path> {
        let probe = self.probe.as_ref()?;
        if probe.allow_rejected_includes {
            return None;
        }
        let walk = self.walk(&probe.root).ok()?;
        walk.inventory.rejected.marker(authored, target)
    }

    pub(crate) fn rejected_template(
        &self,
        project_root: &Path,
        authored: &Path,
        target: &Path,
    ) -> Option<RejectedCompanionInclude> {
        let marker = self.rejected_marker(authored, target)?;
        Some(RejectedCompanionInclude {
            authored: authored
                .strip_prefix(project_root)
                .unwrap_or(authored)
                .to_path_buf(),
            marker: marker
                .strip_prefix(project_root)
                .unwrap_or(marker)
                .to_path_buf(),
        })
    }

    fn has_variant_claim(&self, target: &Path) -> bool {
        let claims = self.snapshot.scope.marked_targets.get(target);
        let Some(probe) = &self.probe else {
            return claims.is_some();
        };
        // Replace only the selected owner's claims, including when a sibling claims the same target.
        probe.scope.marked_targets.contains_key(target)
            || claims.is_some_and(|roots| roots.iter().any(|root| root != &probe.root))
    }

    /// The logical path of a valid member, relative to its class.
    pub fn logical_path(&self, authored: &Path) -> Option<Cow<'_, Path>> {
        let relative = &self.member(authored)?.relative;
        Some(match variant_path(relative).ok()? {
            Some((logical, _)) => Cow::Owned(logical),
            None => Cow::Borrowed(relative),
        })
    }

    pub(super) fn walk(&self, root: &Path) -> Result<&CompanionWalk, &WeftError> {
        self.snapshot
            .skills
            .get(root)
            .expect("directory skill belongs to the discovered project")
            .as_ref()
    }

    pub(super) fn rendered_family(&self, logical: &Path) -> Option<&VariantFamily<PathBuf>> {
        let scope = self
            .probe
            .as_ref()
            .filter(|probe| logical.starts_with(&probe.root))
            .map_or(&self.snapshot.scope, |probe| &probe.scope);
        scope
            .rendered
            .get(logical)
            .filter(|family| family.keys().any(Option::is_some))
    }

    pub(crate) fn select_template(
        &self,
        logical: &Path,
        host: &'static str,
    ) -> TemplateSelection<'_> {
        match self.rendered_family(logical) {
            None => TemplateSelection::Ordinary,
            Some(family) => variant_for_host(family, host)
                .map_or(TemplateSelection::Missing, |path| {
                    TemplateSelection::Selected(path)
                }),
        }
    }

    pub(crate) fn is_selected_markdown(
        &self,
        authored: &Path,
        target: &Path,
        host: &'static str,
    ) -> bool {
        if target.file_name().is_some_and(has_variant_marker) {
            let authored_path = authored
                .parent()
                .and_then(|parent| parent.canonicalize().ok())
                .zip(authored.file_name())
                .map(|(parent, name)| parent.join(name));
            if authored_path.as_deref() != Some(target) {
                return false;
            }
        }
        let logical = match variant_path(authored.file_name().map_or(authored, Path::new)) {
            Ok(Some((logical, _))) => Cow::Owned(authored.with_file_name(logical)),
            Ok(None) => Cow::Borrowed(authored),
            Err(_) => return false,
        };
        self.select_template(&logical, host) == TemplateSelection::Selected(authored)
    }
}
