//! Token accounting probes one skill's safe companions without failing on the unsafe ones.

use super::discovery::{ProbeScope, SourceDiscovery};
use super::skill_scan::{SkillScan, copy_read_error, discover_paths, scan_includes};
use super::types::{CompanionCandidate, CompanionDiscovery};
use super::variant_scope::VariantScope;
use crate::diag::WeftError;
use crate::fs::{has_hidden_component, project_relative};
use crate::ir::{Artifact, Unit};
use crate::variants::{VariantInventory, markdown};
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Debug)]
pub struct TokenCompanionProbe {
    pub discovery: CompanionDiscovery,
    pub errors: Vec<WeftError>,
    pub sources: SourceDiscovery,
}

/// Markdown companions disqualified only by a nested `SKILL.md`, selected for one host so token
/// accounting can detect skipped role dispatches without admitting those files into output.
#[derive(Debug)]
pub struct RejectedCompanionProbe {
    pub candidates: Vec<CompanionCandidate>,
    pub sources: SourceDiscovery,
}

impl SourceDiscovery {
    /// Inspect one directory skill's safe companions and errors from the cached traversal.
    pub fn token_companion_probe(&self, owner: &Artifact, unit: Unit<'_>) -> TokenCompanionProbe {
        let mut result = TokenCompanionProbe {
            discovery: CompanionDiscovery::default(),
            errors: Vec::new(),
            sources: Self {
                snapshot: Arc::clone(&self.snapshot),
                probe: None,
            },
        };
        let Some(root) = unit.directory_skill_root(owner) else {
            return result;
        };
        let mut probe = ProbeScope {
            root: root.to_path_buf(),
            scope: VariantScope::default(),
            allow_rejected_includes: false,
        };
        let walk = match self.walk(root) {
            Ok(walk) => walk,
            Err(error) => {
                result.errors.push(copy_read_error(error));
                return result;
            },
        };
        result
            .errors
            .extend(walk.errors.iter().map(copy_read_error));
        if has_hidden_component(project_relative(unit.source_dir(), root)) {
            result.sources.probe = Some(Arc::new(probe));
            return result;
        }
        for file in &walk.inventory.files {
            probe.scope.admit(file, root, true, true);
        }
        result.sources.probe = Some(Arc::new(probe));
        match discover_paths(
            owner,
            &SkillScan::for_unit(unit),
            walk,
            (&result.sources, false),
            Some(&mut result.errors),
        ) {
            Ok(discovery) => result.discovery = discovery,
            Err(error) => result.errors.push(error),
        }
        result
    }

    /// Select safe Markdown companions that a nested `SKILL.md` pruned, using the full skill's
    /// variant families and include withholding so host overrides and include-only files behave
    /// the same as they would without the stray nested `SKILL.md`.
    pub fn rejected_companion_probe(
        &self,
        owner: &Artifact,
        unit: Unit<'_>,
        host: &'static str,
    ) -> Option<RejectedCompanionProbe> {
        let root = unit.directory_skill_root(owner)?;
        if has_hidden_component(project_relative(unit.source_dir(), root)) {
            return None;
        }
        let walk = self.walk(root).ok()?;
        let pruned_files = &walk.inventory.rejected.pruned_files;
        if pruned_files.is_empty() {
            return None;
        }
        let pruned_paths: BTreeSet<_> = pruned_files
            .iter()
            .map(|file| file.authored.as_path())
            .collect();
        let mut all_files = Vec::with_capacity(walk.inventory.files.len() + pruned_files.len());
        all_files.extend(walk.inventory.files.iter().cloned());
        all_files.extend(pruned_files.iter().cloned());
        all_files.sort_by(|a, b| a.authored.cmp(&b.authored));

        let mut scope = VariantScope::default();
        for file in &all_files {
            scope.admit(file, root, true, true);
        }
        let sources = Self {
            snapshot: Arc::clone(&self.snapshot),
            probe: Some(Arc::new(ProbeScope {
                root: root.to_path_buf(),
                scope,
                allow_rejected_includes: true,
            })),
        };
        let skill = SkillScan::for_unit(unit);
        let (withheld, _) = scan_includes(
            owner,
            &skill,
            &walk.canonical_unit,
            &all_files,
            (&sources, false),
        )
        .ok()?;
        let candidates = select_pruned_candidates(
            (owner, root, &skill),
            (&all_files, &pruned_paths),
            &withheld,
            host,
        );
        (!candidates.is_empty()).then_some(RejectedCompanionProbe {
            candidates,
            sources,
        })
    }
}

fn select_pruned_candidates(
    (owner, root, skill): (&Artifact, &std::path::Path, &SkillScan<'_>),
    (all_files, pruned_paths): (&[crate::fs::CompanionFile], &BTreeSet<&std::path::Path>),
    withheld: &std::collections::BTreeMap<std::path::PathBuf, bool>,
    host: &'static str,
) -> Vec<CompanionCandidate> {
    let project_root = skill.project_root;
    let skill_path = project_relative(skill.source_dir, root);
    let mut variants = VariantInventory::default();
    for file in all_files {
        let relative = project_relative(root, &file.authored);
        // Only UTF-8 Markdown files can render and dispatch roles.
        if !markdown(relative) || relative.to_str().is_none() {
            continue;
        }
        let is_pruned = pruned_paths.contains(file.authored.as_path());
        let candidate = CompanionCandidate {
            relative_path: relative.to_path_buf(),
            source_path: project_relative(project_root, &file.authored).to_path_buf(),
            owner_source_path: project_relative(project_root, &owner.source_path).to_path_buf(),
            file: file.clone(),
        };
        variants.insert(relative, (candidate, is_pruned), true, |included| {
            withheld
                .contains_key(&root.join(included))
                .then(|| skill_path.join(included))
        });
    }
    variants
        .into_selected(host)
        .into_iter()
        .filter_map(|(candidate, is_pruned)| is_pruned.then_some(candidate))
        .collect()
}
