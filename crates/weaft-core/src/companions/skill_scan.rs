//! Build a directory skill's companion inventory from a cached walk.

use super::discovery::SourceDiscovery;
use super::include_scan::{DynamicSites, IncludeScan};
use super::types::{CompanionCandidate, CompanionDiscovery, CompanionFinding};
use crate::diag::WeftError;
use crate::fragments::checked_fragments;
use crate::fs::{CompanionFile, CompanionWalk, project_relative, relative_display};
use crate::ir::{Artifact, ProjectInfo, Unit};
use crate::variants::{markdown, variant_claim};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weaft_hosts::variants::variant_path;

impl SourceDiscovery {
    /// Discover families and static include-only paths without selecting a host.
    pub fn companions(
        &self,
        owner: &Artifact,
        unit: Unit<'_>,
        report_findings: bool,
    ) -> Result<CompanionDiscovery, WeftError> {
        let Some(root) = unit.directory_skill_root(owner) else {
            return Ok(CompanionDiscovery::default());
        };
        let walk = self.walk(root).map_err(copy_read_error)?;
        if let Some(error) = walk.errors.first() {
            return Err(copy_read_error(error));
        }
        let sources = Self {
            snapshot: Arc::clone(&self.snapshot),
            probe: None,
        };
        discover_paths(
            owner,
            &SkillScan::for_unit(unit),
            walk,
            (&sources, report_findings),
            None,
        )
    }

    /// The companions of a directory skill found from a render context, which has no unit.
    pub(crate) fn skill_companions(
        &self,
        owner: &Artifact,
        (project_root, source_dir): (&Path, &Path),
        (contained, declared): (bool, &[String]),
    ) -> Result<CompanionDiscovery, WeftError> {
        let walk = owner
            .source_path
            .parent()
            .and_then(|root| self.snapshot.skills.get(root))
            .ok_or_else(|| WeftError::Read {
                path: owner.source_path.clone(),
                source: Error::new(ErrorKind::NotFound, "not a directory skill of this project"),
            })?
            .as_ref()
            .map_err(copy_read_error)?;
        if let Some(error) = walk.errors.first() {
            return Err(copy_read_error(error));
        }
        let scan = SkillScan {
            project_root,
            source_dir,
            contained,
            declared: Cow::Borrowed(declared),
        };
        discover_paths(owner, &scan, walk, (self, false), None)
    }
}

pub(super) fn copy_read_error(error: &WeftError) -> WeftError {
    let WeftError::Read { path, source } = error else {
        unreachable!("companion walk returned {error}");
    };
    WeftError::Read {
        path: path.clone(),
        source: Error::new(source.kind(), source.to_string()),
    }
}

/// Walk the owning directory and withhold literal include targets on every host.
pub fn discover(owner: &Artifact, unit: Unit<'_>) -> Result<CompanionDiscovery, WeftError> {
    SourceDiscovery::new(unit.project).companions(owner, unit, true)
}

/// The unit facts that companion discovery reads.
pub(super) struct SkillScan<'a> {
    pub(super) project_root: &'a Path,
    pub(super) source_dir: &'a Path,
    pub(super) contained: bool,
    pub(super) declared: Cow<'a, [String]>,
}

impl<'a> SkillScan<'a> {
    pub(super) fn for_unit(unit: Unit<'a>) -> Self {
        Self {
            project_root: &unit.project.root,
            source_dir: unit.source_dir(),
            contained: unit.project.info.plugins_dir.is_some(),
            declared: Cow::Owned(declared_fragments(unit.info())),
        }
    }
}

pub(super) fn scan_includes(
    owner: &Artifact,
    skill: &SkillScan<'_>,
    canonical_unit: &Path,
    files: &[CompanionFile],
    (sources, report_findings): (&SourceDiscovery, bool),
) -> Result<(BTreeMap<PathBuf, bool>, DynamicSites), WeftError> {
    let root = owner
        .source_path
        .parent()
        .expect("directory skill has a source directory");
    let scan = IncludeScan {
        root,
        canonical_unit,
        fragments: &checked_fragments(skill.project_root, skill.contained)?,
        declared: &skill.declared,
        files,
        sources,
    };
    Ok(scan.inventory(owner, report_findings))
}

pub(super) fn discover_paths(
    owner: &Artifact,
    skill: &SkillScan<'_>,
    walk: &CompanionWalk,
    (sources, report_findings): (&SourceDiscovery, bool),
    mut errors: Option<&mut Vec<WeftError>>,
) -> Result<CompanionDiscovery, WeftError> {
    let mut discovery = CompanionDiscovery::default();
    let project_root = skill.project_root;
    let root = owner
        .source_path
        .parent()
        .expect("directory skill has a source directory");
    let (withheld, dynamic) = scan_includes(
        owner,
        skill,
        &walk.canonical_unit,
        &walk.inventory.files,
        (sources, report_findings),
    )?;
    if report_findings {
        discovery.findings = include_findings(owner, (root, project_root), &withheld, dynamic);
    }
    let skill_path = project_relative(skill.source_dir, root);
    let variants = &mut discovery.variants;
    for path in &walk.inventory.marker_dirs {
        variants.check_directory(project_relative(root, path));
    }
    for file in &walk.inventory.files {
        let path = &file.authored;
        let relative = project_relative(root, path);
        let renderable = markdown(relative);
        let included = withheld.contains_key(path);
        if renderable && included {
            discovery.include_only_markdown.push(file.clone());
        }
        if let Some(error) =
            companion_path_error(relative, path, errors.is_some()).filter(|_| !included)
        {
            if let Some(errors) = errors.as_deref_mut() {
                errors.push(error);
                continue;
            }
            return Err(error);
        }
        variants.insert(
            relative,
            CompanionCandidate {
                relative_path: relative.to_path_buf(),
                source_path: project_relative(project_root, path).to_path_buf(),
                owner_source_path: project_relative(project_root, &owner.source_path).to_path_buf(),
                file: file.clone(),
            },
            renderable,
            |included| {
                withheld
                    .contains_key(&root.join(included))
                    .then(|| skill_path.join(included))
            },
        );
    }
    Ok(discovery)
}

fn companion_path_error(relative: &Path, path: &Path, probing: bool) -> Option<WeftError> {
    // Let the variant grammar diagnose marked paths before checking display encoding.
    if relative.to_str().is_some() || variant_path(relative).is_err() {
        return None;
    }
    if probing && variant_claim(relative, markdown(relative)).is_err() {
        return None;
    }
    Some(WeftError::Read {
        path: path.to_path_buf(),
        source: Error::new(ErrorKind::InvalidData, "companion path is not UTF-8"),
    })
}

fn include_findings(
    owner: &Artifact,
    (root, project_root): (&Path, &Path),
    withheld: &BTreeMap<PathBuf, bool>,
    dynamic: DynamicSites,
) -> Vec<CompanionFinding> {
    let skill = &owner.frontmatter.name;
    let mut findings: Vec<_> = dynamic.into_iter().map(|(path, _, tag)| {
        let path = relative_display(project_root, &path);
        CompanionFinding::DynamicInclude {
            message: format!("skill `{skill}`: dynamic template tag `{tag}` in `{path}` cannot determine which companion to withhold"),
        }
    }).collect();
    for (path, conditional) in withheld {
        if *conditional {
            let path = relative_display(root, path);
            findings.push(CompanionFinding::ConditionalInclude {
                message: format!("skill `{skill}`: companion `{path}` is only included conditionally and will not ship"),
            });
        }
    }
    findings
}

pub(crate) fn declared_fragments(info: &ProjectInfo) -> Vec<String> {
    info.template_imports
        .iter()
        .map(|import| import.from.clone())
        .filter(|from| from.starts_with("fragments/"))
        .collect()
}
