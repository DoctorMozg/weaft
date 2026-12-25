//! Discover the file inventory of a directory skill before any host-specific rendering.

use crate::compile::{
    ASK_NAME, check_fragment_root, companion_header, declares_when, fragment_files,
    relative_display, safe_join,
};
use crate::diag::{Diagnostic, WeftError};
use crate::fs::{
    CompanionFile, CompanionWalk, NESTED_SKILL_ERROR, companion_files, has_hidden_component,
    has_variant_marker,
};
use crate::ir::{Artifact, Project, ProjectInfo, Unit};
use crate::parse::leading_frontmatter;
use crate::parse::template_tags::{Blocks, literal_name, split_tag};
use minijinja::Environment;
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
pub use weaft_hosts::variants::variant_path;

#[derive(Debug, Default)]
pub struct CompanionDiscovery {
    pub variants: VariantInventory<CompanionCandidate>,
    pub findings: Vec<CompanionFinding>,
    pub(crate) include_only_markdown: Vec<CompanionFile>,
}

#[derive(Debug)]
pub struct TokenCompanionProbe {
    pub discovery: CompanionDiscovery,
    pub errors: Vec<WeftError>,
    pub sources: SourceDiscovery,
}

#[derive(Debug)]
pub struct CompanionCandidate {
    /// Skill-relative authored path.
    pub relative_path: PathBuf,
    /// Project-relative authored path, including the authored name of a symlink.
    pub source_path: PathBuf,
    /// Project-relative path to the owning `SKILL.md`.
    pub owner_source_path: PathBuf,
    pub(crate) file: CompanionFile,
}

impl CompanionCandidate {
    pub fn is_markdown(&self) -> bool {
        markdown(&self.relative_path)
    }

    pub fn read_bytes(&self) -> Result<Vec<u8>, WeftError> {
        self.file.read_bytes()
    }
}

#[derive(Debug)]
pub enum CompanionFinding {
    DynamicInclude { message: String },
    ConditionalInclude { message: String },
    EmptyRender { host: &'static str, message: String },
}

/// Source directory of an authored directory skill.
pub fn directory_root<'a>(unit: Unit<'a>, owner: &'a Artifact) -> Option<&'a Path> {
    unit.directory_skill_root(owner)
}

#[derive(Debug)]
struct VariantMember {
    relative: PathBuf,
    target: PathBuf,
    marked: bool,
}

/// The checked class-relative paths and canonical identities admitted by the project's units.
#[derive(Debug, Default)]
struct VariantScope {
    members: BTreeMap<PathBuf, VariantMember>,
    marked_targets: BTreeMap<PathBuf, BTreeSet<PathBuf>>,
    rendered: BTreeMap<PathBuf, VariantFamily<PathBuf>>,
}

impl VariantScope {
    fn admit(&mut self, file: &CompanionFile, class_root: &Path, skill: bool, require_utf8: bool) {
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

    fn admit_relative(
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

#[derive(Debug, Default)]
struct SourceSnapshot {
    scope: VariantScope,
    skills: BTreeMap<PathBuf, Result<CompanionWalk, WeftError>>,
}

#[derive(Debug)]
struct ProbeScope {
    root: PathBuf,
    scope: VariantScope,
}

#[derive(Debug, Clone, thiserror::Error)]
#[error(
    "required template `{authored}` is in a subtree rejected at `{marker}`: {NESTED_SKILL_ERROR}"
)]
pub(crate) struct RejectedCompanionInclude {
    authored: PathBuf,
    marker: PathBuf,
}

impl RejectedCompanionInclude {
    pub(crate) fn into_template_error(self) -> minijinja::Error {
        minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            "template load rejected by companion discovery",
        )
        .with_source(self)
    }
}

/// Recognize a reached template load from a subtree pruned by the owning skill's probe.
pub fn is_rejected_companion_include(error: &WeftError) -> bool {
    let error: &(dyn std::error::Error + 'static) = error;
    std::iter::successors(error.source(), |cause| cause.source())
        .any(<dyn std::error::Error + 'static>::is::<RejectedCompanionInclude>)
}

/// A snapshot of accepted source walks, shared across hosts and render environments.
#[derive(Debug, Clone)]
pub struct SourceDiscovery {
    snapshot: Arc<SourceSnapshot>,
    probe: Option<Arc<ProbeScope>>,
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
                for file in &plugin.root_files.members {
                    snapshot.scope.admit(file, unit.source_dir(), false, false);
                }
            }
            for root in unit
                .skills()
                .filter_map(|owner| unit.directory_skill_root(owner))
            {
                let walk = companion_files(unit.source_dir(), root);
                if let Ok(walk) = &walk {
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

    fn member(&self, authored: &Path) -> Option<&VariantMember> {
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

    fn rejected_marker(&self, authored: &Path, target: &Path) -> Option<&Path> {
        let probe = self.probe.as_ref()?;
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

    fn walk(&self, root: &Path) -> Result<&CompanionWalk, &WeftError> {
        self.snapshot
            .skills
            .get(root)
            .expect("directory skill belongs to the discovered project")
            .as_ref()
    }

    fn rendered_family(&self, logical: &Path) -> Option<&VariantFamily<PathBuf>> {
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

fn copy_read_error(error: &WeftError) -> WeftError {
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
struct SkillScan<'a> {
    project_root: &'a Path,
    source_dir: &'a Path,
    contained: bool,
    declared: Cow<'a, [String]>,
}

impl<'a> SkillScan<'a> {
    fn for_unit(unit: Unit<'a>) -> Self {
        Self {
            project_root: &unit.project.root,
            source_dir: unit.source_dir(),
            contained: unit.project.info.plugins_dir.is_some(),
            declared: Cow::Owned(declared_fragments(unit.info())),
        }
    }
}

fn discover_paths(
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
    let scan = IncludeScan {
        root,
        canonical_unit: &walk.canonical_unit,
        fragments: &checked_fragments(project_root, skill.contained)?,
        declared: &skill.declared,
        files: &walk.inventory.files,
        sources,
    };
    let (withheld, dynamic) = scan.inventory(owner, report_findings);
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

fn checked_fragments(root: &Path, contained: bool) -> Result<VariantInventory<PathBuf>, WeftError> {
    check_fragment_root(root, contained).map_err(|source| WeftError::Read {
        path: root.join("fragments"),
        source,
    })?;
    fragment_variants(root)
}

pub(crate) fn fragment_variants(root: &Path) -> Result<VariantInventory<PathBuf>, WeftError> {
    let mut fragments = VariantInventory::default();
    for (_, path) in fragment_files(root)? {
        let name = project_relative(root, &path).to_path_buf();
        fragments.insert(&name, path, true, |_| None);
    }
    Ok(fragments)
}

fn project_relative<'a>(root: &Path, path: &'a Path) -> &'a Path {
    path.strip_prefix(root)
        .expect("unit paths are under the project root")
}

pub(crate) fn markdown(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "md")
}

/// Files with the same logical destination share a fallback and host-specific alternatives.
#[derive(Debug, Clone)]
pub struct VariantInventory<T> {
    families: BTreeMap<PathBuf, VariantFamily<T>>,
    pub errors: Vec<MalformedVariant>,
}

type VariantFamily<T> = BTreeMap<Option<&'static str>, T>;

pub(crate) fn variant_for_host<'a, T>(
    members: &'a VariantFamily<T>,
    host: &'static str,
) -> Option<&'a T> {
    members.get(&Some(host)).or_else(|| members.get(&None))
}

impl<T> Default for VariantInventory<T> {
    fn default() -> Self {
        Self {
            families: BTreeMap::new(),
            errors: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MalformedVariant {
    pub authored: PathBuf,
    pub reason: String,
}

impl<T> VariantInventory<T> {
    pub(crate) fn family(&self, path: &Path) -> Option<&VariantFamily<T>> {
        self.families.get(path)
    }
    pub(crate) fn is_varied(&self, path: &Path) -> bool {
        self.family(path)
            .is_some_and(|family| family.keys().any(Option::is_some))
    }

    pub(crate) fn authored_members(&self) -> impl Iterator<Item = &T> {
        self.families.values().flat_map(BTreeMap::values)
    }
    pub fn diagnostics<'a>(
        &'a self,
        unit: Unit<'a>,
        root: &Path,
        host: Option<&'static str>,
    ) -> impl Iterator<Item = Diagnostic> + 'a {
        let prefix = project_relative(&unit.project.root, root).to_path_buf();
        self.diagnostics_at(prefix, unit.plugin_name(), host)
    }

    pub(crate) fn diagnostics_at<'a>(
        &'a self,
        prefix: PathBuf,
        plugin: Option<&'a str>,
        host: Option<&'static str>,
    ) -> impl Iterator<Item = Diagnostic> + 'a {
        self.errors.iter().map(move |error| {
            crate::plugin::diags::malformed_variant(
                host,
                plugin,
                &prefix.join(&error.authored),
                &error.reason,
            )
        })
    }

    pub fn check_directory(&mut self, path: &Path) {
        if path.file_name().is_some_and(has_variant_marker) {
            self.reject(
                path,
                "variant markers are only allowed in file names".into(),
            );
        }
    }

    pub(crate) fn reject(&mut self, path: &Path, reason: String) {
        self.errors.push(MalformedVariant {
            authored: path.to_path_buf(),
            reason,
        });
    }

    pub(crate) fn insert(
        &mut self,
        path: &Path,
        file: T,
        renderable: bool,
        include_only: impl Fn(&Path) -> Option<PathBuf>,
    ) {
        let (logical, host) = match variant_claim(path, renderable) {
            Ok(Some((logical, host))) => {
                if let Some(included) = [path, logical.as_path()].into_iter().find_map(include_only)
                {
                    if renderable {
                        return;
                    }
                    self.reject(path, format!(
                        "variant family for `{}` uses include-only file `{}`; use a separate include path",
                        logical.display(), included.display()
                    ));
                    return;
                }
                (logical, Some(host))
            },
            Ok(None) if include_only(path).is_some() => return,
            Ok(None) => (path.to_path_buf(), None),
            Err(reason) => {
                self.reject(path, reason);
                return;
            },
        };

        match self.families.entry(logical).or_default().entry(host) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(file);
            },
            std::collections::btree_map::Entry::Occupied(slot) => {
                let reason = format!(
                    "duplicate variant claim for `{}`",
                    slot.key().unwrap_or("fallback")
                );
                self.reject(path, reason);
            },
        }
    }

    /// Return logical destinations in order, including absent families for fallback diagnostics.
    pub fn select(&self, host: &'static str) -> impl Iterator<Item = (&Path, Option<&T>)> {
        self.families
            .iter()
            .map(move |(path, sources)| (path.as_path(), variant_for_host(sources, host)))
    }
}

/// The variant claim of a source name, rejecting the destinations of ADR-0024 determination 3.
pub(crate) fn variant_claim(
    path: &Path,
    renderable: bool,
) -> Result<Option<(PathBuf, &'static str)>, String> {
    let Some((logical, host)) = variant_path(path)? else {
        return Ok(None);
    };
    if logical
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
    {
        return Err("SKILL.md is a reserved entry point; vary an included body instead".into());
    }
    if markdown(&logical) && !renderable {
        return Err(format!(
            "Markdown destination `{}` cannot have variants",
            logical.display()
        ));
    }
    Ok(Some((logical, host)))
}

struct IncludeScan<'a> {
    root: &'a Path,
    canonical_unit: &'a Path,
    fragments: &'a VariantInventory<PathBuf>,
    /// Manifest-declared fragments, which every body reaches through its binding prelude.
    declared: &'a [String],
    files: &'a [CompanionFile],
    sources: &'a SourceDiscovery,
}

type DynamicSites = BTreeSet<(PathBuf, Reverse<usize>, String)>;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum TemplateSource {
    Standalone,
    Included,
    Reached,
}

impl TemplateSource {
    fn for_dependency(tag: &str) -> Self {
        if tag == "include" {
            Self::Included
        } else {
            Self::Reached
        }
    }

    fn opens_conditional(self, tag: &str) -> bool {
        // Macros in an imported or extended file are that file's API, which its user calls by name.
        matches!(tag, "if" | "for" | "call") || (tag == "macro" && self != Self::Reached)
    }

    fn closes_conditional(self, tag: &str) -> bool {
        tag.strip_prefix("end")
            .is_some_and(|open| self.opens_conditional(open))
    }
}

impl IncludeScan<'_> {
    fn targets(&self, name: &str) -> Vec<(PathBuf, bool)> {
        if name == ASK_NAME {
            // The built-in ask template has no source references and shadows a local file.
            return Vec::new();
        }
        if let Some(family) = self.fragments.family(Path::new(name)) {
            return family.values().map(|path| (path.clone(), false)).collect();
        }
        let Some(local) = safe_join(self.root, name) else {
            return Vec::new();
        };
        if let Some(family) = self.sources.rendered_family(&local) {
            return family.values().map(|path| (path.clone(), true)).collect();
        }
        if self
            .files
            .binary_search_by(|file| file.authored.cmp(&local))
            .is_ok()
        {
            return vec![(local, true)];
        }
        if !local.is_file() {
            return Vec::new();
        }
        // A visible alias to a hidden file can load as a template without becoming a candidate.
        if local
            .canonicalize()
            .is_ok_and(|target| target.starts_with(self.canonical_unit))
        {
            vec![(local, false)]
        } else {
            Vec::new()
        }
    }

    fn source<'a>(
        &'a self,
        owner: &'a Artifact,
        path: &Path,
        mode: TemplateSource,
    ) -> Option<Cow<'a, str>> {
        if path == owner.source_path && mode == TemplateSource::Standalone {
            return Some(Cow::Borrowed(&owner.body));
        }
        let canonical;
        let target = if let Some(member) = self.sources.member(path) {
            &member.target
        } else {
            canonical = path.canonicalize().ok()?;
            &canonical
        };
        let rendered = path
            .file_name()
            .and_then(|name| variant_path(Path::new(name)).ok().flatten())
            .is_some_and(|(_, host)| self.sources.is_selected_markdown(path, target, host));
        if (self.sources.is_variant(path, target) && !rendered)
            || self.sources.rejected_marker(path, target).is_some()
        {
            return None;
        }
        // An unrendered reference can point to an unavailable or invalid template.
        let mut source = std::fs::read_to_string(target).ok()?;
        let body = match mode {
            // A legacy fence may be template text when reached, but cannot render standalone.
            TemplateSource::Standalone => companion_header(path, &source).ok()?.1,
            TemplateSource::Included if declares_when(&source) => leading_frontmatter(&source)?.1,
            _ => return Some(Cow::Owned(source)),
        };
        Some(Cow::Owned(source.split_off(source.len() - body.len())))
    }

    fn inventory(
        &self,
        owner: &Artifact,
        report_findings: bool,
    ) -> (BTreeMap<PathBuf, bool>, DynamicSites) {
        let standalone =
            |path: &Path| self.sources.probe.is_none() || self.sources.member(path).is_some();
        let (mut withheld, dynamic) = self.scan(owner, standalone);
        if report_findings && !withheld.is_empty() {
            // Include-only files contribute source edges but cannot run as standalone companions.
            let (reachable, _) = self.scan(owner, |path| {
                standalone(path) && !withheld.contains_key(path)
            });
            for (path, conditional) in &mut withheld {
                if let Some(reachable) = reachable.get(path) {
                    *conditional = *reachable;
                }
            }
        }
        (withheld, dynamic)
    }

    /// The owner, then the declared fragments it reaches, then standalone Markdown companions.
    fn roots(
        &self,
        owner: &Artifact,
        standalone: impl Fn(&Path) -> bool,
    ) -> VecDeque<(PathBuf, TemplateSource, bool)> {
        let mut pending =
            VecDeque::from([(owner.source_path.clone(), TemplateSource::Standalone, false)]);
        pending.extend(
            self.declared
                .iter()
                .flat_map(|name| self.targets(name))
                .map(|(path, _)| (path, TemplateSource::Reached, false)),
        );
        pending.extend(
            self.files
                .iter()
                .map(|file| &file.authored)
                .filter(|path| markdown(path) && standalone(path))
                .map(|path| (path.clone(), TemplateSource::Standalone, false)),
        );
        pending
    }

    fn scan(
        &self,
        owner: &Artifact,
        standalone: impl Fn(&Path) -> bool,
    ) -> (BTreeMap<PathBuf, bool>, DynamicSites) {
        let mut pending = self.roots(owner, standalone);
        let mut scanned = BTreeMap::<(PathBuf, TemplateSource), bool>::new();
        let mut withheld = BTreeMap::new();
        let mut dynamic = BTreeSet::new();
        let expressions = Environment::new();
        while let Some((path, mode, conditional_parent)) = pending.pop_front() {
            let key = (path.clone(), mode);
            if scanned
                .get(&key)
                .is_some_and(|&previous| !previous || conditional_parent)
            {
                continue;
            }
            scanned.insert(key, conditional_parent);
            let Some(source) = self.source(owner, &path, mode) else {
                continue;
            };
            let mut depth = 0usize;
            for block in Blocks::for_inventory(&source) {
                let (tag, argument) = split_tag(&source[block.clone()]);
                match tag {
                    _ if mode.opens_conditional(tag) => depth += 1,
                    _ if mode.closes_conditional(tag) => depth = depth.saturating_sub(1),
                    "include" | "import" | "from" | "extends" => {
                        let name = literal_name(&expressions, tag, argument);
                        if tag == "include" && name.is_none() {
                            // Every scan mode keeps the authored end even when it strips a header.
                            dynamic.insert((
                                path.clone(),
                                Reverse(source.len() - block.start),
                                source[block].trim().to_owned(),
                            ));
                        }
                        let Some(name) = name else {
                            continue;
                        };
                        let conditional = conditional_parent || depth > 0;
                        let mode = TemplateSource::for_dependency(tag);
                        for (target, companion) in self.targets(&name) {
                            if mode == TemplateSource::Included && companion {
                                withheld
                                    .entry(target.clone())
                                    .and_modify(|all| *all &= conditional)
                                    .or_insert(conditional);
                            }
                            pending.push_back((target, mode, conditional));
                        }
                    },
                    _ => {},
                }
            }
        }
        (withheld, dynamic)
    }
}

#[cfg(test)]
#[path = "companions_tests.rs"]
mod tests;
