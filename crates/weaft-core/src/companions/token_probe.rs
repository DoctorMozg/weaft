//! Token accounting probes one skill's safe companions without failing on the unsafe ones.

use super::discovery::{ProbeScope, SourceDiscovery};
use super::skill_scan::{SkillScan, copy_read_error, discover_paths};
use super::types::CompanionDiscovery;
use super::variant_scope::VariantScope;
use crate::diag::WeftError;
use crate::fs::{has_hidden_component, project_relative};
use crate::ir::{Artifact, Unit};
use std::sync::Arc;

#[derive(Debug)]
pub struct TokenCompanionProbe {
    pub discovery: CompanionDiscovery,
    pub errors: Vec<WeftError>,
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
}
