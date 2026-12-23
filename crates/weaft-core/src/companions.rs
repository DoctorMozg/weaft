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
use crate::ir::{Artifact, Project, Unit};
use crate::parse::leading_frontmatter;
use crate::parse::template_tags::{Blocks, literal_name, split_tag};
use minijinja::Environment;
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
        discover_paths(owner, unit, walk, (&sources, report_findings), None)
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
            unit,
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

fn discover_paths(
    owner: &Artifact,
    unit: Unit<'_>,
    walk: &CompanionWalk,
    (sources, report_findings): (&SourceDiscovery, bool),
    mut errors: Option<&mut Vec<WeftError>>,
) -> Result<CompanionDiscovery, WeftError> {
    let mut discovery = CompanionDiscovery::default();
    let project_root = &unit.project.root;
    let root = owner
        .source_path
        .parent()
        .expect("directory skill has a source directory");
    let scan = IncludeScan {
        root,
        canonical_unit: &walk.canonical_unit,
        fragments: &checked_fragments(unit)?,
        declared: &declared_fragments(unit),
        files: &walk.inventory.files,
        sources,
    };
    let (withheld, dynamic) = scan.inventory(owner, report_findings);
    if report_findings {
        discovery.findings = include_findings(owner, (root, project_root), &withheld, dynamic);
    }
    let skill_path = project_relative(unit.source_dir(), root);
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

fn declared_fragments(unit: Unit<'_>) -> Vec<String> {
    unit.info()
        .template_imports
        .iter()
        .map(|import| import.from.clone())
        .filter(|from| from.starts_with("fragments/"))
        .collect()
}

fn checked_fragments(unit: Unit<'_>) -> Result<VariantInventory<PathBuf>, WeftError> {
    let root = &unit.project.root;
    check_fragment_root(root, unit.project.info.plugins_dir.is_some()).map_err(|source| {
        WeftError::Read {
            path: root.join("fragments"),
            source,
        }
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

/// Return the stripped name only when the source uses the registry's canonical variant spelling.
pub fn variant_path(path: &Path) -> Result<Option<(PathBuf, &'static str)>, String> {
    if path
        .parent()
        .is_some_and(|parent| parent.iter().any(has_variant_marker))
    {
        return Err("variant markers are only allowed in file names".into());
    }
    let Some(name) = path.file_name().filter(|name| has_variant_marker(name)) else {
        return Ok(None);
    };
    let name = name.to_str().ok_or("variant file name is not UTF-8")?;
    let Some((stem, suffix)) = name.split_once("##") else {
        return Ok(None);
    };
    if stem.is_empty() || suffix.contains("##") {
        return Err("expected a nonempty stem and exactly one variant marker".into());
    }
    let (id, extension) = suffix
        .find('.')
        .map_or((suffix, ""), |dot| suffix.split_at(dot));
    let host = weaft_hosts::capability::by_id(id).ok_or_else(|| {
        let ids = weaft_hosts::capability::known_ids();
        format!(
            "unknown variant host `{id}`; expected one of: {}",
            ids.join(", ")
        )
    })?;
    let dest = format!("{stem}{extension}");
    let dest_path = Path::new(&dest);
    let canonical = match dest_path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) => format!(
            "{}##{}.{ext}",
            dest_path.file_stem().expect("file stem").to_string_lossy(),
            host.id
        ),
        None => format!("{dest}##{}", host.id),
    };
    if name != canonical {
        return Err(format!("noncanonical variant spelling; use `{canonical}`"));
    }
    Ok(Some((path.with_file_name(dest), host.id)))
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
mod tests {
    use super::{CompanionCandidate, CompanionDiscovery, CompanionFinding, discover};
    use crate::compile::{CompanionRender, RenderCtx, relative_display, render, render_companion};
    use crate::diag::WeftError;
    use crate::ir::{Artifact, Unit};
    use crate::params::{ParamValues, resolve};
    use crate::parse::load_project;
    use crate::plugin::test_support::Tree;
    use minijinja::ErrorKind;
    use std::error::Error;
    use std::fmt::Write as _;
    use std::path::Path;
    use std::process::Command;
    use weaft_hosts::capability::{CLAUDE_CODE, CODEX, known_ids};
    use weaft_hosts::kind::ArtifactKind;

    const PLACEHOLDER_PATTERNS: &str = "{% include \"references/missing-pattern.md\" %}\n";

    fn tree(tag: &str, body: &str) -> Tree {
        let tree = Tree::new(
            tag,
            "parameters:\n  flag:\n    type: bool\n    default: false\n",
        );
        tree.file(
            "skills/translate/SKILL.md",
            &format!("---\nname: translate\ndescription: Translate.\n---\n{body}"),
        );
        tree
    }

    fn owner(unit: Unit<'_>) -> &Artifact {
        unit.skills()
            .find(|skill| skill.frontmatter.name == "translate")
            .unwrap()
    }

    fn paths(discovery: &CompanionDiscovery) -> Vec<String> {
        discovery
            .variants
            .select(CODEX.id)
            .filter_map(|(_, candidate)| candidate)
            .map(|candidate| relative_display(Path::new(""), &candidate.relative_path))
            .collect()
    }

    fn candidate<'a>(discovery: &'a CompanionDiscovery, path: &str) -> &'a CompanionCandidate {
        discovery
            .variants
            .select(CODEX.id)
            .filter_map(|(_, candidate)| candidate)
            .find(|candidate| candidate.relative_path == Path::new(path))
            .unwrap_or_else(|| panic!("missing {path} in {:?}", paths(discovery)))
    }

    fn emitted(result: CompanionRender) -> (Vec<u8>, Vec<CompanionFinding>) {
        match result {
            CompanionRender::Emitted { bytes, findings } => (bytes, findings),
            CompanionRender::Omitted { when } => panic!("unexpected omission for {when}"),
        }
    }

    fn error_chain(error: &dyn Error) -> String {
        let mut message = error.to_string();
        let mut cause = error.source();
        while let Some(error) = cause {
            write!(message, "\n{error}").expect("writing to a String cannot fail");
            cause = error.source();
        }
        message
    }

    fn assert_render_error(
        error: WeftError,
        expected_host: &str,
        expected_artifact: &str,
        expected_kind: ErrorKind,
    ) -> minijinja::Error {
        assert_eq!(
            miette::Diagnostic::code(&error).unwrap().to_string(),
            "weaft::compile::render"
        );
        let WeftError::Render {
            host,
            artifact,
            source,
        } = error
        else {
            panic!("unexpected typed render error: {error:?}");
        };
        assert_eq!(host, expected_host);
        assert_eq!(artifact, expected_artifact);
        assert_eq!(source.kind(), expected_kind, "{source}");
        *source
    }

    #[test]
    fn discovery_preserves_relative_paths_for_default_manifest() {
        const CHILD: &str = "WEAFT_TEST_DEFAULT_MANIFEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            for manifest in ["weaft.yaml", "./weaft.yaml", "."] {
                let project = load_project(Path::new(manifest)).unwrap();
                let unit = project.units()[0];
                let discovery = discover(owner(unit), unit)
                    .unwrap_or_else(|error| panic!("{manifest}: {error:?}"));
                assert!(discovery.findings.is_empty(), "{manifest}");
                assert_eq!(paths(&discovery), ["references/guide.md"], "{manifest}");
                let file = candidate(&discovery, "references/guide.md");
                assert_eq!(
                    file.source_path,
                    Path::new("skills/translate/references/guide.md")
                );
                assert_eq!(
                    file.owner_source_path,
                    Path::new("skills/translate/SKILL.md")
                );
            }
            return;
        }

        let tree = tree("companion-default-manifest", "Directory skill.");
        tree.file("skills/translate/references/guide.md", "Guide.");
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                concat!(
                    module_path!(),
                    "::discovery_preserves_relative_paths_for_default_manifest"
                )
                .split_once("::")
                .unwrap()
                .1,
            ])
            .env(CHILD, "1")
            .current_dir(tree.root())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn discovery_uses_actual_directory_skill_classification() {
        let tree = tree("companion-classification", "directory");
        tree.file("skills/translate/references/ok.md", "eligible")
            .prose("skills/translate.md")
            .prose("skills/flat.md")
            .file("skills/flat/references/stray.md", "flat has no source tree")
            .file(
                "skills/reclassified/SKILL.md",
                "---\nkind: subagent\nname: reclassified\ndescription: Agent.\n---\nAgent",
            )
            .file("skills/reclassified/sibling.md", "{{ inert")
            .file(
                "instructions/SKILL.md",
                "---\nkind: skill\nname: pseudo\ndescription: Flat.\n---\nFlat",
            )
            .file("instructions/subdir/sibling.md", "{{ inert");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let actual: Vec<_> = unit
            .artifacts()
            .iter()
            .map(|artifact| {
                let inventory = discover(artifact, unit).unwrap();
                (
                    artifact.frontmatter.name.as_str(),
                    artifact.kind,
                    paths(&inventory).len(),
                )
            })
            .collect();
        for row in [
            ("translate", ArtifactKind::Skill, 1),
            ("flat", ArtifactKind::Skill, 0),
            ("reclassified", ArtifactKind::Subagent, 0),
            ("pseudo", ArtifactKind::Skill, 0),
        ] {
            assert!(actual.contains(&row), "{actual:?}");
        }
        assert_eq!(actual.len(), 4);
        assert_eq!(
            owner(unit).source_path,
            tree.root().join("skills/translate/SKILL.md")
        );
    }

    #[test]
    fn discovery_sorts_visible_candidates_and_preserves_raw_bytes_and_provenance() {
        let tree = tree("companion-sorted-raw", "directory");
        let raw = "---\r\nwhen: false\r\n---\r\n{{ host.id }}\r\n";
        tree.file("skills/translate/scripts/run.sh", "${#arr[@]}\n")
            .file("skills/translate/references/z.md.j2", raw)
            .file("skills/translate/references/y.MD", raw)
            .file("skills/translate/references/a.md", "{{ host.id }}\n")
            .file("skills/translate/.hidden.md", "hidden")
            .file("skills/translate/.private/hidden.md", "hidden")
            .dir("skills/translate/data");
        let blob = [0, 255, b'\r', b'\n', b'{'];
        std::fs::write(tree.root().join("skills/translate/data/blob.bin"), blob).unwrap();

        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        assert_eq!(
            paths(&discovery),
            [
                "data/blob.bin",
                "references/a.md",
                "references/y.MD",
                "references/z.md.j2",
                "scripts/run.sh",
            ],
        );
        assert!(discovery.findings.is_empty());
        let params = ParamValues::new();
        for host in [&CODEX, &CLAUDE_CODE] {
            let context = RenderCtx::for_unit(unit, host, &params);
            for (path, bytes) in [
                ("data/blob.bin", blob.as_slice()),
                ("references/y.MD", raw.as_bytes()),
                ("references/z.md.j2", raw.as_bytes()),
                ("scripts/run.sh", b"${#arr[@]}\n"),
            ] {
                let file = candidate(&discovery, path);
                assert!(!file.is_markdown(), "{path} was classified as Markdown");
                assert_eq!(file.read_bytes().unwrap(), bytes);
                assert_eq!(file.source_path, Path::new("skills/translate").join(path));
                assert_eq!(
                    file.owner_source_path,
                    Path::new("skills/translate/SKILL.md")
                );
                let (output, findings) = emitted(render_companion(owner, file, &context).unwrap());
                assert_eq!(output, bytes, "{path}");
                assert!(findings.is_empty());
            }
        }
        let markdown = candidate(&discovery, "references/a.md");
        assert!(markdown.is_markdown());
        assert_eq!(markdown.read_bytes().unwrap(), b"{{ host.id }}\n");
    }

    #[test]
    fn discovery_rejects_nested_skill_md() {
        let tree = tree("companion-nested-skill", "root");
        tree.file("skills/translate/extra/SKILL.md", "nested");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let Err(error) = discover(owner(unit), unit) else {
            panic!("nested SKILL.md registered as a companion");
        };
        let message = error_chain(&error);
        assert!(
            message.contains("extra") && message.contains("SKILL.md"),
            "{message}"
        );
    }

    #[test]
    fn discovery_traverses_a_contained_directory_named_skill_md() {
        let tree = tree("companion-skill-named-directory", "root");
        let path = "examples/SKILL.md/sample.js";
        let body = "const host = '{{ host.id }}';\r\n";
        tree.file(&format!("skills/translate/{path}"), body);

        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        assert_eq!(paths(&discovery), [path]);
        let file = candidate(&discovery, path);
        assert_eq!(file.source_path, Path::new("skills/translate").join(path));
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        let (bytes, findings) = emitted(render_companion(owner, file, &context).unwrap());
        assert_eq!(bytes, body.as_bytes());
        assert!(findings.is_empty());
    }

    #[test]
    #[cfg(unix)]
    fn discovery_dereferences_in_root_aliases_and_skips_hidden_targets() {
        use std::os::unix::fs::symlink;

        let tree = tree("companion-symlink-aliases", "root");
        tree.file("shared/data/value.bin", "shared")
            .file(".internal/private.txt", "private");
        let skill = tree.root().join("skills/translate");
        symlink("../../shared/data/value.bin", skill.join("a.bin")).unwrap();
        symlink("../../shared/data", skill.join("b")).unwrap();
        symlink("../../.internal/private.txt", skill.join("hidden-file.txt")).unwrap();
        symlink("../../.internal", skill.join("hidden-dir")).unwrap();

        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let discovery = discover(owner(unit), unit).unwrap();
        assert_eq!(paths(&discovery), ["a.bin", "b/value.bin"]);
        for file in discovery
            .variants
            .select(CODEX.id)
            .filter_map(|(_, file)| file)
        {
            assert!(!file.is_markdown());
            assert_eq!(file.read_bytes().unwrap(), b"shared");
            assert_eq!(
                file.source_path,
                Path::new("skills/translate").join(&file.relative_path)
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn hidden_directory_alias_does_not_claim_a_variant_marker() {
        use std::os::unix::fs::symlink;

        let tree = tree("companion-hidden-marker-alias", "root");
        tree.file(".internal/private.txt", "private");
        symlink(
            "../../.internal",
            tree.root().join("skills/translate/tools##codex"),
        )
        .unwrap();

        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let variants = discover(owner(unit), unit).unwrap().variants;
        assert!(variants.errors.is_empty(), "{:?}", variants.errors);
        assert!(variants.select(CODEX.id).next().is_none());
    }

    #[test]
    #[cfg(unix)]
    fn discovery_rejects_root_escapes_and_symlink_cycles() {
        use std::os::unix::fs::symlink;

        let outside = Tree::new("companion-outside-root", "");
        for (tag, name, target) in [
            ("companion-outside-alias", "escape", outside.root()),
            ("companion-cycle", "loop", Path::new(".")),
        ] {
            let tree = tree(tag, "root");
            symlink(target, tree.root().join("skills/translate").join(name)).unwrap();
            let project = tree.load().unwrap();
            let unit = project.units()[0];
            let Err(error) = discover(owner(unit), unit) else {
                panic!("{name} was traversed");
            };
            let message = error_chain(&error);
            assert!(message.contains(name), "{message}");
        }
    }

    #[test]
    fn standalone_markdown_uses_its_skill_context_without_parent_locals() {
        let tree = Tree::collection("companion-owning-context", "");
        tree.file(
            "plugins/alpha/skills/translate/SKILL.md",
            "---\nname: translate\ndescription: Translate.\n---\n{% set parent_only = 'no' %}",
        )
        .file(
            "plugins/alpha/skills/translate/references/context.md",
            concat!(
                "prefix  {{- 'trimmed' }}\n",
                "{{ project.name }}/{{ plugin.name }}/{{ skill.name }}/{{ params.topic }}\n",
                "{{ host.id }}/{{ host.kind.disposition }}/{{ host.supports.skill }}\n",
                "{% include 'value.md' %}",
                "{% include 'fragments/value.md' %}",
                "{% if parent_only is undefined %}fresh{% endif %}\n",
                "{{ ask('Which language?') }}\n",
            ),
        )
        .file("plugins/alpha/skills/translate/value.md", "skill-local\n")
        .file("plugins/alpha/value.md", "wrong plugin root\n")
        .file("value.md", "wrong project root\n")
        .file("fragments/value.md", "project-fragment\n");
        let project = tree.load().unwrap();
        let unit = project.units()[1];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = resolve(
            &unit.info().parameters,
            &[("topic".into(), "French".into())],
        )
        .unwrap();
        let file = candidate(&discovery, "references/context.md");
        for (host, host_line, ask) in [
            (
                &CODEX,
                "codex/native/True",
                "Ask the user before crossing the sandbox boundary; Codex gates approvals itself. Ask the user: \"Which language?\".",
            ),
            (
                &CLAUDE_CODE,
                "claude-code/native/True",
                "Use the `AskUserQuestion` tool to ask the user: \"Which language?\".",
            ),
        ] {
            let context = RenderCtx::for_unit(unit, host, &params);
            assert_eq!(render(owner, &context).unwrap(), "");
            let (bytes, findings) = emitted(render_companion(owner, file, &context).unwrap());
            assert_eq!(
                bytes,
                format!(
                    "prefixtrimmed\nd/alpha/translate/French\n{host_line}\nskill-local\nproject-fragment\nfresh\n{ask}\n"
                )
                .into_bytes()
            );
            assert!(findings.is_empty());
        }
    }

    #[test]
    fn matching_plugin_candidates_keep_distinct_authored_paths_through_render() {
        let tree = Tree::collection("companion-cross-unit-provenance", "");
        tree.prose("plugins/alpha/skills/translate/SKILL.md")
            .prose("plugins/beta/skills/translate/SKILL.md")
            .file(
                "plugins/alpha/skills/translate/references/common.md",
                "---\nwhen: host.id == 'codex'\n---\nAlpha notes\n",
            )
            .file(
                "plugins/beta/skills/translate/references/common.md",
                "Beta notes\n",
            );
        let project = tree.load().unwrap();
        let units = project.units();
        let params = ParamValues::new();
        for (name, source, owning_source, expected) in [
            (
                "alpha",
                "plugins/alpha/skills/translate/references/common.md",
                "plugins/alpha/skills/translate/SKILL.md",
                b"Alpha notes\n".as_slice(),
            ),
            (
                "beta",
                "plugins/beta/skills/translate/references/common.md",
                "plugins/beta/skills/translate/SKILL.md",
                b"Beta notes\n",
            ),
        ] {
            let unit = *units
                .iter()
                .find(|unit| unit.plugin_name() == Some(name))
                .unwrap();
            let owner = owner(unit);
            let discovery = discover(owner, unit).unwrap();
            assert_eq!(paths(&discovery), ["references/common.md"]);
            let file = candidate(&discovery, "references/common.md");
            assert_eq!(file.source_path, Path::new(source));
            assert_eq!(file.owner_source_path, Path::new(owning_source));
            let codex = RenderCtx::for_unit(unit, &CODEX, &params);
            let (bytes, findings) = emitted(render_companion(owner, file, &codex).unwrap());
            assert_eq!(bytes, expected);
            assert!(findings.is_empty());

            let claude = RenderCtx::for_unit(unit, &CLAUDE_CODE, &params);
            let result = render_companion(owner, file, &claude).unwrap();
            if name == "alpha" {
                assert!(matches!(
                    result,
                    CompanionRender::Omitted { when } if when == "host.id == 'codex'"
                ));
            } else {
                let (bytes, findings) = emitted(result);
                assert_eq!(bytes, expected);
                assert!(findings.is_empty());
            }
        }
    }

    #[test]
    fn render_rejects_crossed_companion_owners_and_unit_contexts() {
        let tree = Tree::collection("companion-crossed-render", "");
        for name in ["alpha", "beta"] {
            let dir = format!("plugins/{name}/skills/translate");
            tree.prose(&format!("{dir}/SKILL.md"))
                .file(&format!("{dir}/common.md"), "{{ plugin.name }}");
        }
        let project = tree.load().unwrap();
        let units = project.units();
        let [project_unit, alpha, beta] = units.as_slice() else {
            panic!("expected the project and both plugins");
        };
        let alpha_owner = owner(*alpha);
        let beta_owner = owner(*beta);
        let discovery = discover(alpha_owner, *alpha).unwrap();
        let file = candidate(&discovery, "common.md");
        let params = ParamValues::new();
        for (owner, unit) in [
            (beta_owner, *beta),
            (alpha_owner, *beta),
            (alpha_owner, *project_unit),
        ] {
            let context = RenderCtx::for_unit(unit, &CODEX, &params);
            let error = render_companion(owner, file, &context).unwrap_err();
            let source = assert_render_error(
                error,
                "codex",
                "translate/common.md",
                ErrorKind::InvalidOperation,
            );
            assert!(
                source
                    .to_string()
                    .contains(&file.owner_source_path.display().to_string()),
                "{source}"
            );
        }
    }

    #[test]
    fn standalone_markdown_render_error_has_typed_host_and_preserves_missing_include_cause() {
        let tree = tree("companion-typed-host", PLACEHOLDER_PATTERNS);
        tree.file(
            "skills/translate/references/placeholder-patterns.md",
            PLACEHOLDER_PATTERNS,
        );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let file = candidate(&discovery, "references/placeholder-patterns.md");
        let params = ParamValues::new();
        for (host, id) in [(&CODEX, "codex"), (&CLAUDE_CODE, "claude-code")] {
            let context = RenderCtx::for_unit(unit, host, &params);
            let Err(companion_error) = render_companion(owner, file, &context) else {
                panic!("the companion's missing include rendered successfully on {id}");
            };
            let ordinary_error = render(owner, &context).unwrap_err();
            for (error, label) in [
                (
                    companion_error,
                    "translate/references/placeholder-patterns.md",
                ),
                (ordinary_error, "translate"),
            ] {
                assert!(
                    error.to_string().contains(&format!("{id}: {label}")),
                    "{error}"
                );
                let source = assert_render_error(error, id, label, ErrorKind::TemplateNotFound);
                assert!(source.to_string().contains("references/missing-pattern.md"));
            }
        }
    }

    #[test]
    fn invalid_registered_fragment_preserves_claude_host_and_syntax_cause() {
        let tree = tree("companion-fragment-registration-error", "unused\n");
        let fragment = "fragments/bad.j2";
        tree.file(fragment, "{% broken");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CLAUDE_CODE, &params);
        let error = render(owner(unit), &context).unwrap_err();
        assert_render_error(error, "claude-code", fragment, ErrorKind::SyntaxError);
    }

    #[test]
    #[cfg(unix)]
    fn escaped_fragment_root_preserves_claude_host_and_containment_cause() {
        use std::os::unix::fs::symlink;

        let outside = Tree::new("companion-fragment-escape-target", "");
        outside.file("external.j2", "{% include 'local.md' %}");
        let tree = Tree::collection("companion-fragment-containment-error", "");
        tree.file(
            "plugins/alpha/skills/translate/SKILL.md",
            "---\nname: translate\ndescription: Translate.\n---\n{% include 'fragments/external.j2' %}",
        )
        .file("plugins/alpha/skills/translate/local.md", "Local companion.");
        symlink(outside.root(), tree.root().join("fragments")).unwrap();
        let project = tree.load().unwrap();
        let unit = project.units()[1];
        let discovery_error = discover(owner(unit), unit).unwrap_err();
        assert!(error_chain(&discovery_error).contains("resolves outside the project"));
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CLAUDE_CODE, &params);
        let error = render(owner(unit), &context).unwrap_err();
        let source = assert_render_error(
            error,
            "claude-code",
            "fragments",
            ErrorKind::InvalidOperation,
        );
        assert!(
            source.to_string().contains("resolves outside the project"),
            "{source}"
        );
    }

    #[test]
    fn retained_companion_body_rejects_undefined_interpolation_like_ordinary_skill() {
        let body = "Result: {{ params.missing_host }}\n";
        let tree = tree("companion-strict-body", body);
        tree.file(
            "skills/translate/strict.md",
            &format!("---\nwhen: host.id == 'codex'\n---\n{body}"),
        );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        let ordinary_error = render(owner, &context).unwrap_err();
        assert_render_error(
            ordinary_error,
            "codex",
            "translate",
            ErrorKind::UndefinedError,
        );
        let Err(error) = render_companion(owner, candidate(&discovery, "strict.md"), &context)
        else {
            panic!("the retained companion accepted an undefined interpolation");
        };
        assert_render_error(
            error,
            "codex",
            "translate/strict.md",
            ErrorKind::UndefinedError,
        );
    }

    #[test]
    fn invalid_utf8_markdown_keeps_inventory_and_fails_when_rendered() {
        let tree = tree("companion-invalid-utf8", "root");
        std::fs::write(tree.root().join("skills/translate/invalid.md"), [0xff]).unwrap();
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let file = candidate(&discovery, "invalid.md");
        let params = ParamValues::new();
        let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
        let Err(WeftError::Read { path, source }) = render_companion(owner, file, &ctx) else {
            panic!("invalid UTF-8 in Markdown did not yield a read error");
        };
        assert!(path.ends_with("skills/translate/invalid.md"), "{path:?}");
        assert_eq!(source.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn standalone_fences_accept_bom_crlf_empty_escape_and_unclosed_prose() {
        let tree = tree("companion-header-fences", "root");
        tree.file(
            "skills/translate/bom.md",
            "\u{feff}---\r\nwhen: host_is(\"codex\")\r\n---\r\nbody\n",
        )
        .file(
            "skills/translate/escape.md",
            "---\n---\n---\nname: literal\n---\n{{ host.id }}\n",
        )
        .file(
            "skills/translate/prose.md",
            "---\nwhen: false\n{{ host.id }}\n",
        );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        for (path, expected) in [
            ("bom.md", b"body\n".as_slice()),
            ("escape.md", b"---\nname: literal\n---\ncodex\n"),
            ("prose.md", b"---\nwhen: false\ncodex\n"),
        ] {
            let (bytes, findings) =
                emitted(render_companion(owner, candidate(&discovery, path), &context).unwrap());
            assert_eq!(bytes, expected, "{path}");
            assert!(findings.is_empty());
        }
    }

    #[test]
    fn malformed_and_non_string_headers_fail_before_rendering_the_body() {
        for (tag, header, help) in [
            ("companion-unknown-key", "name: nope", "name"),
            ("companion-bool-header", "when: false", "expression"),
            ("companion-seq-header", "- when", "mapping"),
            ("companion-malformed-yaml", "when: [", "when"),
        ] {
            let tree = tree(tag, "root");
            tree.file(
                "skills/translate/bad.md",
                &format!("---\n{header}\n---\n{{% broken"),
            );
            let project = tree.load().unwrap();
            let unit = project.units()[0];
            let owner = owner(unit);
            let discovery = discover(owner, unit).unwrap();
            let params = ParamValues::new();
            let context = RenderCtx::for_unit(unit, &CODEX, &params);
            let Err(error) = render_companion(owner, candidate(&discovery, "bad.md"), &context)
            else {
                panic!("{tag} parsed and rendered");
            };
            assert!(matches!(&error, WeftError::Frontmatter { .. }), "{error:?}");
            let message = format!("{error:?}");
            assert!(
                message.contains("bad.md") && message.contains(help),
                "{message}"
            );
        }
    }

    const MALFORMED_GATED_BODIES: &[(&str, &str)] = &[
        ("companion-false-malformed", "{% include 'leaf.md' %}\n{{"),
        (
            "companion-false-unmatched-quote",
            "{{ \"unfinished\n{# {% include 'example.md' %} #}\n{% include 'leaf.md' %}",
        ),
        (
            "companion-false-same-double-quote",
            "{{ \"unfinished\n{% include \"leaf.md\" %}",
        ),
        (
            "companion-false-same-single-quote",
            "{{ 'unfinished\n{% include 'leaf.md' %}",
        ),
        (
            "companion-false-quote-in-comment",
            "{{ \"unfinished\n{# \" {% include 'example.md' %} #}\n{% include 'leaf.md' %}",
        ),
        (
            "companion-false-quote-in-raw",
            "{{ \"unfinished\n{% raw %}\" {% include 'example.md' %}{% endraw %}\n{% include 'leaf.md' %}",
        ),
        (
            "companion-false-closed-string-before-error",
            "{% include 'leaf.md' %}\n{{ \"literal\n{% include 'example.md' %}\nstill literal\" + (",
        ),
        (
            "companion-false-independent-comment",
            "{{ \"literal {% include 'example.md' %} {#\" + (\n{% include 'leaf.md' %}\n{# author note #}",
        ),
        (
            "companion-false-independent-raw-block",
            "{{ \"literal {% include 'example.md' %} {% raw %}\" + (\n{% include 'leaf.md' %}\n{% raw %}author note{% endraw %}",
        ),
        (
            "companion-false-comment-marker-before-raw-block",
            "{{ \"literal {#\" + (\n{% include 'leaf.md' %}\n{% raw %} #} {% include 'example.md' %} {% endraw %}",
        ),
        (
            "companion-false-raw-opener-before-comment",
            "{{ \"literal {% raw %}\" + (\n{% include 'leaf.md' %}\n{# {% endraw %} {% include 'example.md' %} #}",
        ),
        (
            "companion-false-inline-raw-example-in-recovered-comment",
            "{{ \"unfinished\n{# \" {% raw %} {% include 'example.md' %} #}\n{% include 'leaf.md' %}\n{% endraw %}",
        ),
        (
            "companion-false-same-line-raw-example-in-recovered-comment",
            "{{ \"unfinished {# \" {% raw %} {% include 'example.md' %} #}\n{% include 'leaf.md' %}\n{% endraw %}",
        ),
        (
            "companion-false-complete-raw-example-in-recovered-comment",
            "{{ \"unfinished {# \" note {% raw %} {% include 'example.md' %} #} {% include 'leaf.md' %} {% endraw %}",
        ),
        (
            "companion-false-logical-word-in-recovered-comment",
            "{{ \"unfinished {# \" and then (see this) {% raw %} {% include 'example.md' %} #} {% include 'leaf.md' %} {% endraw %}",
        ),
        (
            "companion-false-parenthetical-prose-in-recovered-comment",
            "{{ \"unfinished {# \" and (see this) {% raw %} {% include 'example.md' %} #} {% include 'leaf.md' %} {% endraw %}",
        ),
        (
            "companion-false-recovery-resumes-at-comment",
            "{{ \"literal {% include 'example.md' %}\n{# \" author note\n{{ \"{#\" }} #}\n{% include 'leaf.md' %}",
        ),
    ];

    #[test]
    fn false_resolved_parameter_omits_even_a_malformed_body_and_retains_its_expression() {
        for &(tag, body) in MALFORMED_GATED_BODIES {
            assert_omitted_malformed_companion(tag, body);
        }
    }

    #[test]
    fn malformed_companion_preserves_a_closed_comment_after_an_unfinished_expression() {
        assert_omitted_malformed_companion(
            "companion-false-unquoted-comment",
            "{{ (\n{# {% include 'example.md' %} #}\n{% include 'leaf.md' %}",
        );
    }

    #[test]
    fn malformed_companion_preserves_an_independent_raw_block_on_the_same_line() {
        for (name, continuation) in [
            ("plus", "+ ("),
            ("and", "and ("),
            ("and-adjacent", "and("),
            ("equal", "== ("),
            ("not-equal", "!=("),
            ("greater-equal", ">= ("),
            ("in", "in ("),
        ] {
            let body = format!(
                "{{{{ \"literal {{#\" {continuation} {{% raw %}} #}} {{% include 'example.md' %}} {{% endraw %}}\n{{% include 'leaf.md' %}}"
            );
            assert_omitted_malformed_companion(
                &format!("companion-false-same-line-raw-{name}"),
                &body,
            );
        }
    }

    fn assert_omitted_malformed_companion(tag: &str, body: &str) {
        let tree = tree(tag, "root");
        tree.file(
            "skills/translate/phases/gated.md",
            &format!("---\nwhen: params.flag\n---\n{body}"),
        )
        .file("skills/translate/leaf.md", "Source only")
        .file("skills/translate/example.md", "Standalone");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        assert_eq!(
            paths(&discovery),
            ["example.md", "phases/gated.md"],
            "{tag}"
        );
        let file = candidate(&discovery, "phases/gated.md");
        assert_eq!(
            file.source_path,
            Path::new("skills/translate/phases/gated.md")
        );
        let defaults = resolve(&unit.info().parameters, &[]).unwrap();
        let context = RenderCtx::for_unit(unit, &CODEX, &defaults);
        assert!(matches!(
            render_companion(owner, file, &context).unwrap(),
            CompanionRender::Omitted { when } if when == "params.flag"
        ));
        let overrides = [("flag".into(), "true".into())];
        let params = resolve(&unit.info().parameters, &overrides).unwrap();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        assert!(matches!(
            render_companion(owner, file, &context),
            Err(WeftError::Render { source, .. }) if source.kind() == ErrorKind::SyntaxError
        ));
    }

    #[test]
    fn malformed_companion_recovers_includes_after_a_separate_closed_quote() {
        let tree = tree("companion-separate-interrupted-quote", "root");
        tree.file(
            "skills/translate/gated.md",
            concat!(
                "---\nwhen: params.flag\n---\n",
                "{{ \"literal {#\" + \"unfinished\n",
                "{% include \"first.md\" %}\n",
                "{% include 'second.md' %}\n",
                "{# {% include 'example.md' %} #}",
            ),
        )
        .file("skills/translate/first.md", "Source only")
        .file("skills/translate/second.md", "Source only")
        .file("skills/translate/example.md", "Standalone");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        assert_eq!(paths(&discovery), ["example.md", "gated.md"]);
        let file = candidate(&discovery, "gated.md");
        let defaults = resolve(&unit.info().parameters, &[]).unwrap();
        let context = RenderCtx::for_unit(unit, &CODEX, &defaults);
        assert!(matches!(
            render_companion(owner, file, &context).unwrap(),
            CompanionRender::Omitted { .. }
        ));
        let overrides = [("flag".into(), "true".into())];
        let params = resolve(&unit.info().parameters, &overrides).unwrap();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        assert!(matches!(
            render_companion(owner, file, &context),
            Err(WeftError::Render { source, .. }) if source.kind() == ErrorKind::SyntaxError
        ));
    }

    #[test]
    fn strict_conditions_preserve_valid_short_circuit_and_undefined_membership_semantics() {
        let tree = tree("companion-strict-valid", "root");
        for (name, expression) in [
            ("membership", r#"host.id in [params.missing_host, "codex"]"#),
            ("short", "false and params.missing_host.member"),
            ("default", "params.missing_host | default(true)"),
            ("silent-typo", r#"host.id == "codx""#),
        ] {
            tree.file(
                &format!("skills/translate/{name}.md"),
                &format!("---\nwhen: {expression}\n---\n{name}\n"),
            );
        }
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = ParamValues::new();
        for (host, member) in [(&CODEX, true), (&CLAUDE_CODE, false)] {
            let context = RenderCtx::for_unit(unit, host, &params);
            assert!(matches!(
                render_companion(owner, candidate(&discovery, "short.md"), &context).unwrap(),
                CompanionRender::Omitted { .. }
            ));
            assert!(matches!(
                render_companion(owner, candidate(&discovery, "silent-typo.md"), &context).unwrap(),
                CompanionRender::Omitted { .. }
            ));
            let (bytes, findings) = emitted(
                render_companion(owner, candidate(&discovery, "default.md"), &context).unwrap(),
            );
            assert_eq!(bytes, b"default\n");
            assert!(findings.is_empty());
            let rendered =
                render_companion(owner, candidate(&discovery, "membership.md"), &context).unwrap();
            if member {
                let (bytes, findings) = emitted(rendered);
                assert_eq!(bytes, b"membership\n");
                assert!(findings.is_empty());
            } else {
                assert!(matches!(
                    rendered,
                    CompanionRender::Omitted { when }
                    if when == r#"host.id in [params.missing_host, "codex"]"#
                ));
            }
        }
    }

    #[test]
    fn condition_context_exposes_only_resolved_params_and_host_wide_facts() {
        let tree = Tree::collection("companion-condition-context", "");
        tree.prose("plugins/alpha/skills/translate/SKILL.md").file(
            "plugins/alpha/skills/translate/context.md",
            concat!(
                "---\nwhen: >-\n",
                "  host.id == 'codex' and host.display_name == 'OpenAI Codex'\n",
                "  and host.kind is undefined and host.supports is undefined\n",
                "  and project is undefined and skill is undefined and plugin is undefined\n",
                "---\ncorrect context\n",
            ),
        );
        let project = tree.load().unwrap();
        let unit = project.units()[1];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        let (bytes, findings) = emitted(
            render_companion(owner, candidate(&discovery, "context.md"), &context).unwrap(),
        );
        assert_eq!(bytes, b"correct context\n");
        assert!(findings.is_empty());
    }

    #[test]
    fn undefined_non_boolean_and_misspelled_host_conditions_report_actionable_errors() {
        for (tag, expr, expected) in [
            (
                "companion-undefined-when",
                "params.missing_host",
                "undefined",
            ),
            ("companion-string-when", "params.mode", "type: bool"),
            ("companion-unknown-host-when", r#"host_is("codx")"#, "codx"),
        ] {
            let tree = tree(tag, "root");
            tree.file(
                "skills/translate/references/check.md",
                &format!("---\nwhen: {expr}\n---\nbody\n"),
            );
            let project = tree.load().unwrap();
            let unit = project.units()[0];
            let owner = owner(unit);
            let discovery = discover(owner, unit).unwrap();
            let params =
                resolve(&unit.info().parameters, &[("mode".into(), "true".into())]).unwrap();
            let context = RenderCtx::for_unit(unit, &CODEX, &params);
            let Err(error) = render_companion(
                owner,
                candidate(&discovery, "references/check.md"),
                &context,
            ) else {
                panic!("condition {expr:?} unexpectedly succeeded");
            };
            let message = error_chain(&error);
            for part in ["translate/references/check.md", "codex", expected] {
                assert!(message.contains(part), "missing {part:?} in {message:?}");
            }
            if expected == "codx" {
                for id in known_ids() {
                    assert!(message.contains(id), "missing known host {id} in {message}");
                }
            }
        }
    }

    #[test]
    fn strict_condition_rejects_undefined_in_boolean_context() {
        let tree = tree("companion-strict-boolean", "root");
        tree.file(
            "skills/translate/strict.md",
            "---\nwhen: not params.missing_host\n---\nWould ship in a lenient environment\n",
        );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        let Err(error) = render_companion(owner, candidate(&discovery, "strict.md"), &context)
        else {
            panic!("the condition accepted an undefined operand to not");
        };
        assert_render_error(
            error,
            "codex",
            "translate/strict.md",
            ErrorKind::UndefinedError,
        );
    }

    #[test]
    fn authored_empty_and_rendered_blank_files_ship_but_only_the_latter_warns() {
        let tree = tree("companion-empty-render", "root");
        tree.file("skills/translate/references/blank.md", "")
            .file("skills/translate/references/ws.md", "\n")
            .file("skills/translate/data/__init__.py", "")
            .file(
                "skills/translate/references/forgotten.md",
                "{% if false %}text{% endif %}\n",
            );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        for (path, expected) in [
            ("references/blank.md", b"".as_slice()),
            ("references/ws.md", b"\n"),
            ("data/__init__.py", b""),
        ] {
            let (bytes, findings) =
                emitted(render_companion(owner, candidate(&discovery, path), &context).unwrap());
            assert_eq!(bytes, expected, "{path}");
            assert!(findings.is_empty(), "{findings:?}");
        }
        let path = "references/forgotten.md";
        let (bytes, findings) =
            emitted(render_companion(owner, candidate(&discovery, path), &context).unwrap());
        assert_eq!(bytes, b"\n");
        let [
            CompanionFinding::EmptyRender {
                host: "codex",
                message,
            },
        ] = findings.as_slice()
        else {
            panic!("expected one attributed finding, got {findings:?}");
        };
        for part in ["translate", path, "when:"] {
            assert!(message.contains(part), "{message}");
        }
    }

    fn static_resolution_tree() -> Tree {
        let tree = tree(
            "companion-static-resolution",
            concat!(
                "{# {% include 'comment.md' %} #}\n",
                "{% raw %}{% include 'raw.md' %}{% endraw %}\n",
                "{% import 'macros.md' as m %}\n",
                "{% from 'from.j2' import word %}\n",
                "{% import 'fragments/macro.j2' as f %}\n",
                "{{ m.word() }}{{ word() }}{{ f.word() }}\n",
                "{% include 'fragments/fallback.md' %}\n",
                "{% include 'fragments/shadow.md' %}\n",
                "{% if false %}{% include './dot-prefix.md' %}{% endif %}\n",
            ),
        );
        for (path, contents) in [
            ("comment.md", "notice"),
            ("raw.md", "raw tag"),
            ("header.md", "quoted header example"),
            (
                "header-demo.md",
                "---\nwhen: >-\n  '{% include \"header.md\" %}' is string\n---\nhello",
            ),
            (
                "macros.md",
                "{% macro word() %}{%- include 'import-leaf.md' -%}{% endmacro %}",
            ),
            (
                "from.j2",
                "{% macro word() %}{% include 'from-leaf.md' %}{% endmacro %}",
            ),
            ("child.md", "{% extends 'base.j2' %}"),
            ("base.j2", "{% include 'extends-leaf.md' %}"),
            ("import-leaf.md", "import"),
            ("from-leaf.md", "from"),
            ("extends-leaf.md", "extends"),
            ("fragment-leaf.j2", "{% include 'inner.md' %}"),
            ("inner.md", "fragment"),
            ("unreferenced.j2", "{% include 'unreferenced-leaf.md' %}"),
            (
                "unreferenced-leaf.md",
                "Only the unreferenced raw file mentions me",
            ),
            ("fragments/fallback.md", "fallback"),
            ("fragments/shadow.md", "local shadow"),
            ("dot-prefix.md", "unresolvable dot prefix"),
        ] {
            tree.file(&format!("skills/translate/{path}"), contents);
        }
        tree.file(
            "fragments/macro.j2",
            "{% macro word() %}{% include 'fragment-leaf.j2' %}{% endmacro %}",
        )
        .file("fragments/shadow.md", "registered fragment");
        tree
    }

    #[test]
    fn static_scan_uses_actual_resolution_and_retains_other_template_operations() {
        let tree = static_resolution_tree();
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        assert_eq!(
            paths(&discovery),
            [
                "base.j2",
                "child.md",
                "comment.md",
                "dot-prefix.md",
                "fragments/shadow.md",
                "from.j2",
                "header-demo.md",
                "header.md",
                "macros.md",
                "raw.md",
                "unreferenced-leaf.md",
                "unreferenced.j2",
            ]
        );
        let params = ParamValues::new();
        let output = render(owner, &RenderCtx::for_unit(unit, &CODEX, &params)).unwrap();
        for expected in ["importfromfragment", "fallback", "registered fragment"] {
            assert!(output.contains(expected), "{output}");
        }
        assert!(!output.contains("local shadow"), "{output}");
    }

    #[test]
    fn static_scan_withholds_adjacent_string_literal_targets() {
        let tree = tree(
            "companion-adjacent-literals",
            concat!(
                "{% include \"leaf\" '.md' %}",
                "{% include ((\"paren\" \"\\u002emd\")) ignore missing %}",
                "{% from 'helpers' '.j2' import word %}{{ word() }}",
                "{% include ['missing.md', 'dynamic' '.md'] ignore missing %}",
            ),
        );
        tree.file("skills/translate/leaf.md", "Direct. ")
            .file("skills/translate/paren.md", "Parenthesized. ")
            .file(
                "skills/translate/helpers.j2",
                "{% macro word() %}{% include 'transitive.md' %}{% endmacro %}",
            )
            .file("skills/translate/transitive.md", "Transitive. ")
            .file("skills/translate/dynamic.md", "Fallback.");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let params = ParamValues::new();
        let rendered = render(owner, &RenderCtx::for_unit(unit, &CODEX, &params)).unwrap();
        assert_eq!(rendered, "Direct. Parenthesized. Transitive. Fallback.");

        let discovery = discover(owner, unit).unwrap();
        assert_eq!(paths(&discovery), ["dynamic.md", "helpers.j2"]);
        assert!(matches!(
            discovery.findings.as_slice(),
            [CompanionFinding::DynamicInclude { message }] if message.contains("['missing.md', 'dynamic' '.md']")
        ));
    }

    #[test]
    fn reached_legacy_markdown_keeps_literal_includes_in_its_fence() {
        let tree = tree(
            "companion-reached-legacy-fence",
            "{% include 'legacy.md' %}",
        );
        tree.file(
            "skills/translate/legacy.md",
            "---\nlabel: \"{% include 'leaf.md' %}\"\n---\nLegacy body.",
        )
        .file("skills/translate/leaf.md", "Inlined leaf.");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        assert!(paths(&discovery).is_empty(), "{discovery:?}");
        let params = ParamValues::new();
        let rendered = render(owner, &RenderCtx::for_unit(unit, &CODEX, &params)).unwrap();
        assert!(rendered.contains("Inlined leaf."), "{rendered}");
    }

    #[test]
    fn reached_legacy_raw_block_preserves_runtime_companion() {
        let tree = tree("companion-legacy-raw", "{% include 'legacy.md' %}");
        tree.file(
            "skills/translate/legacy.md",
            concat!(
                "---\nlabel: \"{% raw %}\"\n---\n",
                "{% include 'keep.md' %}\n{% endraw %}\n",
                "{% include 'leaf.md' %}",
            ),
        )
        .file("skills/translate/keep.md", "Standalone runtime file.")
        .file("skills/translate/leaf.md", "Inlined leaf.");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        assert_eq!(
            render(owner, &context).unwrap(),
            "---\nlabel: \"\"\n---\n{% include 'keep.md' %}\n\nInlined leaf."
        );
        let discovery = discover(owner, unit).unwrap();
        assert_eq!(paths(&discovery), ["keep.md"]);
        assert!(discovery.findings.is_empty(), "{discovery:?}");
        let (bytes, _) =
            emitted(render_companion(owner, candidate(&discovery, "keep.md"), &context).unwrap());
        assert_eq!(bytes, b"Standalone runtime file.");
    }

    #[test]
    fn dynamic_include_advisories_count_authored_sites_across_scan_modes() {
        for (tag, authored_tags, expected) in [
            ("single", "{% include chosen %}", 1),
            (
                "repeated",
                "{% include chosen %}\r\n{% include chosen %}",
                2,
            ),
        ] {
            let tree = tree(tag, "{% include 'legacy.md' %}");
            tree.file(
                "skills/translate/legacy.md",
                &format!("\u{feff}---\r\nlabel: Legacy\r\n---\r\n{authored_tags}"),
            );
            let project = tree.load().unwrap();
            let unit = project.units()[0];
            let discovery = discover(owner(unit), unit).unwrap();
            assert_eq!(discovery.findings.len(), expected, "{discovery:?}");
            for finding in discovery.findings {
                assert!(matches!(
                    finding,
                    CompanionFinding::DynamicInclude { message }
                        if message.contains("legacy.md") && message.contains("include chosen")
                ));
            }
        }
    }

    #[test]
    fn static_scan_warns_for_dynamic_and_only_conditionally_included_targets() {
        let tree = tree(
            "companion-static-advisories",
            concat!(
                "{% if host.id == 'codex' %}{% include 'conditional.md' %}{% endif %}",
                "{% if params.flag %}{% include 'always.md' %}{% endif %}",
                "{% include 'always.md' %}",
                "{% set chosen = 'dynamic.md' %}{% include chosen %}",
            ),
        );
        tree.file(
            "skills/translate/conditional.md",
            "codex branch\n{% include 'conditional-leaf.md' %}",
        )
        .file("skills/translate/conditional-leaf.md", "codex leaf\n")
        .file("skills/translate/always.md", "every host\n")
        .file("skills/translate/dynamic.md", "dynamic\n");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        assert_eq!(paths(&discovery), ["dynamic.md"]);
        assert_eq!(discovery.findings.len(), 3, "{:?}", discovery.findings);
        assert!(
            discovery.findings.iter().any(|finding| matches!(
                finding,
                CompanionFinding::DynamicInclude { message }
                    if message.contains("translate") && message.contains("include chosen")
            )),
            "{:?}",
            discovery.findings
        );
        assert!(
            discovery.findings.iter().any(|finding| matches!(
                finding,
                CompanionFinding::ConditionalInclude { message }
                    if message.contains("translate") && message.contains("conditional.md")
                        && !message.contains("always.md")
            )),
            "{:?}",
            discovery.findings
        );
        assert!(discovery.findings.iter().any(|finding| matches!(
            finding,
            CompanionFinding::ConditionalInclude { message } if message.contains("conditional-leaf.md")
        )));
        let params = resolve(&unit.info().parameters, &[]).unwrap();
        for (host, expected) in [
            (&CODEX, "codex branch\ncodex leaf\nevery host\ndynamic\n"),
            (&CLAUDE_CODE, "every host\ndynamic\n"),
        ] {
            let context = RenderCtx::for_unit(unit, host, &params);
            assert_eq!(render(owner, &context).unwrap(), expected);
        }
    }

    #[test]
    fn static_scan_warns_for_targets_included_only_inside_loop_macro_or_call_blocks() {
        for (tag, body) in [
            (
                "companion-loop-only",
                "{% for x in [] %}{% include 'phases/loop.md' %}{% endfor %}",
            ),
            (
                "companion-uncalled-macro",
                "{% macro unused() %}{% include 'phases/loop.md' %}{% endmacro %}",
            ),
            (
                "companion-call-block",
                "{% macro wrap() %}{{ caller() }}{% endmacro %}\
                 {% call wrap() %}{% include 'phases/loop.md' %}{% endcall %}",
            ),
        ] {
            let tree = tree(tag, body);
            tree.file("skills/translate/phases/loop.md", "loop body\n");
            let project = tree.load().unwrap();
            let unit = project.units()[0];
            let discovery = discover(owner(unit), unit).unwrap();
            assert!(paths(&discovery).is_empty(), "{tag}: {discovery:?}");
            assert!(
                matches!(
                    discovery.findings.as_slice(),
                    [CompanionFinding::ConditionalInclude { message }]
                        if message.contains("translate") && message.contains("phases/loop.md")
                ),
                "{tag}: {discovery:?}"
            );
        }
    }

    #[test]
    fn static_scan_keeps_loop_included_target_unconditional_when_also_included_directly() {
        let tree = tree(
            "companion-loop-and-direct",
            "{% for x in [] %}{% include 'phases/loop.md' %}{% endfor %}\
             {% include 'phases/loop.md' %}",
        );
        tree.file("skills/translate/phases/loop.md", "loop body\n");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let discovery = discover(owner(unit), unit).unwrap();
        assert!(paths(&discovery).is_empty(), "{discovery:?}");
        assert!(discovery.findings.is_empty(), "{discovery:?}");
    }

    #[test]
    fn static_scan_preserves_conditional_advice_in_a_source_only_cycle() {
        let tree = tree("companion-rootless-cycle", "root");
        tree.file(
            "skills/translate/a.md",
            "{% if params.flag %}{% include 'b.md' %}{% endif %}",
        )
        .file("skills/translate/b.md", "{% include 'a.md' %}");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let discovery = discover(owner(unit), unit).unwrap();
        assert!(paths(&discovery).is_empty(), "{discovery:?}");
        assert!(
            matches!(
                discovery.findings.as_slice(),
                [CompanionFinding::ConditionalInclude { message }] if message.contains("`b.md`")
            ),
            "{discovery:?}"
        );
    }

    #[test]
    fn source_only_target_of_omitted_fragment_chain_never_becomes_when_omission() {
        let tree = tree("companion-omitted-transitive", "root");
        tree.file(
            "skills/translate/start.md",
            "---\nwhen: host_is(\"claude-code\")\n---\n{% include 'fragments/branch.j2' %}",
        )
        .file("fragments/branch.j2", "{% include 'leaf.md' %}")
        .file("skills/translate/leaf.md", "leaf inlined\n");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        assert_eq!(paths(&discovery), ["start.md"]);
        let file = candidate(&discovery, "start.md");
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CLAUDE_CODE, &params);
        let (bytes, findings) = emitted(render_companion(owner, file, &context).unwrap());
        assert_eq!(bytes, b"leaf inlined\n");
        assert!(findings.is_empty());
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        assert!(matches!(
            render_companion(owner, file, &context).unwrap(),
            CompanionRender::Omitted { when } if when == r#"host_is("claude-code")"#
        ));
    }

    #[test]
    fn nested_registered_fragment_include_enforces_when_only_when_reached() {
        let caller = "Before\n{% include 'fragments/branch.j2' %}After\n";
        let tree = tree("companion-nested-annotated-fragment", caller);
        tree.file("skills/translate/caller.md", caller)
            .file(
                "fragments/branch.j2",
                "{% if params.flag %}{% include 'fragments/annotated.md' %}{% endif %}",
            )
            .file(
                "fragments/annotated.md",
                "---\nwhen: host.id == 'codex'\n---\nNested body\n",
            );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let file = candidate(&discovery, "caller.md");

        let defaults = resolve(&unit.info().parameters, &[]).unwrap();
        let skipped = RenderCtx::for_unit(unit, &CODEX, &defaults);
        assert_eq!(render(owner, &skipped).unwrap(), "Before\nAfter\n");
        let (bytes, findings) = emitted(render_companion(owner, file, &skipped).unwrap());
        assert_eq!(bytes, b"Before\nAfter\n");
        assert!(findings.is_empty());

        let enabled = resolve(&unit.info().parameters, &[("flag".into(), "true".into())]).unwrap();
        let reached = RenderCtx::for_unit(unit, &CODEX, &enabled);
        let Err(companion_error) = render_companion(owner, file, &reached) else {
            panic!("the nested annotated fragment rendered in a companion");
        };
        for error in [render(owner, &reached).unwrap_err(), companion_error] {
            let message = error_chain(&error);
            for expected in ["fragments/annotated.md", "when", "{% if"] {
                assert!(message.contains(expected), "{message}");
            }
        }
    }

    #[test]
    fn retained_companion_executes_include_guard_but_preserves_literal_template_prose() {
        let tree = tree("companion-retained-include", "root");
        tree.file(
            "skills/translate/reached.md",
            "{% set name = 'annotated.md' %}{% include name %}",
        )
        .file(
            "skills/translate/annotated.md",
            "---\nwhen: host.id == 'codex'\n---\nsource",
        )
        .file(
            "skills/translate/escapes.md",
            r#"{% raw %}{{ x }}{% endraw %} / {{ "{#" }}{# silent #}"#,
        );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        let Err(error) = render_companion(owner, candidate(&discovery, "reached.md"), &context)
        else {
            panic!("the reached annotated include was accepted");
        };
        let message = error_chain(&error);
        for expected in ["translate/reached.md", "annotated.md", "{% if"] {
            assert!(message.contains(expected), "{message}");
        }
        let (bytes, findings) = emitted(
            render_companion(owner, candidate(&discovery, "escapes.md"), &context).unwrap(),
        );
        assert_eq!(bytes, b"{{ x }} / {#");
        assert!(findings.is_empty());
    }

    // BEGIN D13 TOKEN COMPANION PROBE DISCOVERY FIXTURES
    const NESTED_SKILL_ERROR: &str = "nested SKILL.md in skill directory";

    fn selected_probe_paths(discovery: &CompanionDiscovery) -> Vec<&Path> {
        discovery
            .variants
            .select(CODEX.id)
            .map(|(logical, candidate)| {
                candidate
                    .unwrap_or_else(|| panic!("unexpected unselected family {logical:?}"))
                    .relative_path
                    .as_path()
            })
            .collect()
    }

    fn assert_invalid_companion(error: &WeftError, authored: &Path, reason: &str) {
        let WeftError::Read { path, source } = error else {
            panic!("unexpected discovery error: {error:?}");
        };
        assert_eq!(path, authored);
        assert_eq!(source.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(source.to_string(), reason);
    }

    fn assert_nested_skill_errors(errors: &[WeftError], paths: &[&Path]) {
        assert_eq!(
            errors.len(),
            paths.len(),
            "unexpected discovery errors: {errors:?}"
        );
        for (error, path) in errors.iter().zip(paths) {
            assert_invalid_companion(error, path, NESTED_SKILL_ERROR);
        }
    }

    fn cached_walk_tree() -> Tree {
        let tree = tree("token-probe-cached-walk", "Parent skill.");
        tree.file(
            "skills/translate/a-obsolete/0-before.md",
            "inside invalid tree",
        )
        .file("skills/translate/a-obsolete/SKILL.md", "nested")
        .file(
            "skills/translate/m-usable/summary.md",
            "For {{ host.id }}.\n",
        )
        .file(
            "skills/translate/z-obsolete/0-before.md",
            "inside invalid tree",
        )
        .file("skills/translate/z-obsolete/SKILL.md", "nested")
        .file(
            "skills/translate/z-obsolete/0-queued/notes.md",
            "inside invalid tree",
        );
        tree
    }

    #[test]
    fn token_companion_probe_reuses_the_walk_and_keeps_strict_error_precedence() {
        use super::SourceDiscovery;

        let tree = cached_walk_tree();
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let root = owner.source_path.parent().unwrap();
        let high = root.join("z-obsolete/SKILL.md");
        let low = root.join("a-obsolete/SKILL.md");
        let early_file = Path::new("a-obsolete/0-before.md");
        let late_file = Path::new("z-obsolete/0-before.md");
        let queued_file = Path::new("z-obsolete/0-queued/notes.md");
        let sources = SourceDiscovery::new(&project);
        std::fs::remove_file(&high).unwrap();
        let params = ParamValues::new();

        for _ in 0..2 {
            let probe = sources.token_companion_probe(owner, unit);
            assert_nested_skill_errors(&probe.errors, &[&high, &low]);
            assert_eq!(
                selected_probe_paths(&probe.discovery),
                [Path::new("m-usable/summary.md")]
            );
            for path in [early_file, late_file, queued_file] {
                assert_eq!(
                    probe.sources.logical_path(&root.join(path)),
                    None,
                    "{path:?}"
                );
            }
            let summary = candidate(&probe.discovery, "m-usable/summary.md");
            let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
            let (bytes, _) = emitted(render_companion(owner, summary, &ctx).unwrap());
            assert_eq!(bytes, b"For codex.\n");
            assert_invalid_companion(
                &sources.companions(owner, unit, false).unwrap_err(),
                &high,
                NESTED_SKILL_ERROR,
            );
        }

        let refreshed = SourceDiscovery::new(&project);
        assert_invalid_companion(
            &refreshed.companions(owner, unit, false).unwrap_err(),
            &low,
            NESTED_SKILL_ERROR,
        );
        let probe = refreshed.token_companion_probe(owner, unit);
        assert_nested_skill_errors(&probe.errors, &[&low]);
        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [Path::new("m-usable/summary.md"), late_file, queued_file]
        );
        assert_eq!(probe.sources.logical_path(&root.join(early_file)), None);
        for path in [late_file, queued_file] {
            assert_eq!(
                probe.sources.logical_path(&root.join(path)).as_deref(),
                Some(path)
            );
        }
    }

    #[test]
    fn token_companion_probe_includes_healthy_skill_members() {
        use super::SourceDiscovery;

        let tree = tree("token-probe-healthy-skill", "Parent skill.");
        tree.file(
            "skills/translate/references/guide.md",
            "For {{ host.id }}.\n",
        )
        .file("skills/translate/scripts/check##codex.sh", "#!/bin/sh\n");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let root = owner.source_path.parent().unwrap();
        let sources = SourceDiscovery::new(&project);
        let probe = sources.token_companion_probe(owner, unit);
        let expected = [
            Path::new("references/guide.md"),
            Path::new("scripts/check##codex.sh"),
        ];

        assert!(probe.errors.is_empty(), "{:?}", probe.errors);
        assert!(probe.discovery.variants.errors.is_empty());
        assert_eq!(selected_probe_paths(&probe.discovery), expected);
        assert_eq!(
            probe
                .sources
                .logical_path(&root.join(expected[0]))
                .as_deref(),
            Some(expected[0])
        );
        assert_eq!(
            probe
                .sources
                .logical_path(&root.join(expected[1]))
                .as_deref(),
            Some(Path::new("scripts/check.sh"))
        );
        let params = ParamValues::new();
        let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
        let guide = candidate(&probe.discovery, "references/guide.md");
        let (bytes, _) = emitted(render_companion(owner, guide, &ctx).unwrap());
        assert_eq!(bytes, b"For codex.\n");
    }

    #[cfg(unix)]
    fn assert_unsafe_template_rendering(owner: &Artifact, ctx: &RenderCtx<'_>) {
        let mut caller = owner.clone();
        caller.body = "{% include 'a-escape/external.txt' %}".into();
        let escape = render(&caller, ctx).unwrap_err();
        let cause = assert_render_error(escape, "codex", "translate", ErrorKind::InvalidOperation);
        assert!(
            cause
                .to_string()
                .contains("resolves outside the project: `a-escape/external.txt`")
        );
        caller.body = "{% include '.shelf/private.txt' %}".into();
        let hidden = render(&caller, ctx).unwrap_err();
        assert_render_error(hidden, "codex", "translate", ErrorKind::TemplateNotFound);
        caller.body = "{% include 'c-hidden-alias.txt' %}".into();
        assert_eq!(render(&caller, ctx).unwrap(), "Private template.\n");
    }

    #[cfg(unix)]
    fn created_non_utf8_entry(result: std::io::Result<()>) -> bool {
        match result {
            Ok(()) => true,
            // APFS rejects invalid UTF-8 names at creation with EILSEQ.
            Err(error) if cfg!(target_os = "macos") && error.raw_os_error() == Some(92) => false,
            Err(error) => panic!("creating non-UTF-8 fixture: {error}"),
        }
    }

    #[test]
    #[cfg(unix)]
    fn token_companion_probe_excludes_unsafe_entries_and_keeps_authored_error_paths() {
        use super::SourceDiscovery;
        use std::ffi::OsString;
        use std::os::unix::{ffi::OsStringExt, fs::symlink};

        let outside = Tree::new("token-probe-unsafe-entry-target", "");
        outside.file("external.txt", "Outside.");
        let tree = tree("token-probe-unsafe-entries", "Parent skill.");
        tree.file("skills/translate/.shelf/private.txt", "Private template.\n")
            .file("skills/translate/z-visible.md", "Useful notes.\n");
        let root = tree.root().join("skills/translate");
        symlink(outside.root(), root.join("a-escape")).unwrap();
        symlink(".", root.join("b-loop")).unwrap();
        for name in ["c-hidden-alias.txt", "c-hidden-variant##codex.txt"] {
            symlink(".shelf/private.txt", root.join(name)).unwrap();
        }
        symlink("z-visible.md", root.join(".hidden-authored.md")).unwrap();
        let non_utf8 = root.join(OsString::from_vec(b"d-non-utf8-\xff.md".to_vec()));
        let created = created_non_utf8_entry(std::fs::write(&non_utf8, "Unrepresentable path."));
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let sources = SourceDiscovery::new(&project);
        let probe = sources.token_companion_probe(owner, unit);

        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [Path::new("z-visible.md")]
        );
        assert!(probe.discovery.variants.errors.is_empty());
        let [escape, cycle, rest @ ..] = probe.errors.as_slice() else {
            panic!("unexpected typed discovery errors: {:?}", probe.errors);
        };
        assert_invalid_companion(escape, &root.join("a-escape"), "resolves outside the unit");
        assert_invalid_companion(cycle, &root.join("b-loop"), "companion directory cycle");
        assert_eq!(rest.len(), usize::from(created));
        if created {
            assert_invalid_companion(&rest[0], &non_utf8, "companion path is not UTF-8");
        }
        assert_eq!(
            probe
                .sources
                .logical_path(&root.join("z-visible.md"))
                .as_deref(),
            Some(Path::new("z-visible.md"))
        );
        for name in [
            "a-escape/external.txt",
            "b-loop/z-visible.md",
            ".shelf/private.txt",
            ".hidden-authored.md",
            "c-hidden-alias.txt",
            "c-hidden-variant##codex.txt",
        ] {
            assert_eq!(probe.sources.logical_path(&root.join(name)), None, "{name}");
        }

        let params = ParamValues::new();
        for view in [&sources, &probe.sources] {
            let ctx = RenderCtx::with_sources(unit, &CODEX, &params, view);
            assert_unsafe_template_rendering(owner, &ctx);
        }
    }

    #[test]
    #[cfg(unix)]
    fn token_companion_probe_rejects_missing_and_escaped_owner_roots() {
        use super::SourceDiscovery;
        use std::os::unix::fs::symlink;

        let outside = Tree::new("token-probe-unsafe-owner-target", "");
        outside.file("outside.md", "Outside.");
        let tree = tree("token-probe-unsafe-owner", "Parent skill.");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let root = owner.source_path.parent().unwrap();
        std::fs::remove_dir_all(root).unwrap();
        let missing = SourceDiscovery::new(&project).token_companion_probe(owner, unit);
        assert!(selected_probe_paths(&missing.discovery).is_empty());
        let [WeftError::Read { path, source }] = missing.errors.as_slice() else {
            panic!("unexpected missing-root errors: {:?}", missing.errors);
        };
        assert_eq!(path.as_path(), root);
        assert_eq!(source.kind(), std::io::ErrorKind::NotFound);

        symlink(outside.root(), root).unwrap();
        let sources = SourceDiscovery::new(&project);
        let probe = sources.token_companion_probe(owner, unit);

        assert!(selected_probe_paths(&probe.discovery).is_empty());
        assert!(probe.discovery.variants.errors.is_empty());
        assert_eq!(probe.sources.logical_path(&root.join("outside.md")), None);
        let [error] = probe.errors.as_slice() else {
            panic!("unexpected unsafe-root errors: {:?}", probe.errors);
        };
        assert_invalid_companion(error, root, "resolves outside the unit");
    }

    #[test]
    #[cfg(unix)]
    fn token_companion_probe_keeps_malformed_variants_separate_from_read_errors() {
        use super::SourceDiscovery;
        use std::os::unix::fs::symlink;

        let tree = tree("token-probe-distinct-errors", "Parent skill.");
        tree.file("skills/translate/m-invalid##codx.md", "Malformed variant.")
            .file("skills/translate/z-readable.md", "Useful notes.");
        let root = tree.root().join("skills/translate");
        let broken = root.join("a-dangling.txt");
        symlink("absent.txt", &broken).unwrap();
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let sources = SourceDiscovery::new(&project);
        let probe = sources.token_companion_probe(owner(unit), unit);

        let [WeftError::Read { path, source }] = probe.errors.as_slice() else {
            panic!("unexpected typed discovery errors: {:?}", probe.errors);
        };
        assert_eq!(path.as_path(), broken.as_path());
        assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
        let [variant] = probe.discovery.variants.errors.as_slice() else {
            panic!(
                "unexpected variant errors: {:?}",
                probe.discovery.variants.errors
            );
        };
        assert_eq!(variant.authored, Path::new("m-invalid##codx.md"));
        assert!(variant.reason.contains("unknown variant host `codx`"));
        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [Path::new("z-readable.md")]
        );
    }

    #[cfg(unix)]
    fn partial_alias_tree() -> Tree {
        use std::os::unix::fs::symlink;

        let tree = tree(
            "token-probe-alias-scope",
            "{% include 'payload-template.txt' %}",
        );
        tree.file("shared/payload.txt", "Payload template.\n")
            .file("shared/neighbor.txt", "Independent template.\n")
            .file("skills/translate/a-retired/SKILL.md", "nested")
            .file(
                "skills/translate/m-readable/summary.md",
                "{% include 'neighbor-template.txt' %}",
            )
            .file("skills/translate/z-retired/SKILL.md", "nested")
            .prose("skills/neighbor/SKILL.md")
            .file("skills/neighbor/nested/SKILL.md", "nested");
        let root = tree.root().join("skills/translate");
        let neighbor = tree.root().join("skills/neighbor/neighbor##codex.txt");
        for name in ["payload##codex.txt", "payload-template.txt"] {
            symlink("../../shared/payload.txt", root.join(name)).unwrap();
        }
        symlink("../../shared/neighbor.txt", &neighbor).unwrap();
        symlink(
            "../../shared/neighbor.txt",
            root.join("neighbor-template.txt"),
        )
        .unwrap();
        tree
    }

    #[test]
    #[cfg(unix)]
    fn token_companion_probe_admits_only_its_owners_partial_aliases() {
        use super::SourceDiscovery;
        use crate::compile::is_raw_variant_include;

        let tree = partial_alias_tree();
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let root = owner.source_path.parent().unwrap();
        let marked = root.join("payload##codex.txt");
        let alias = root.join("payload-template.txt");
        let neighbor = tree.root().join("skills/neighbor/neighbor##codex.txt");
        let sources = SourceDiscovery::new(&project);
        let high = root.join("z-retired/SKILL.md");
        let low = root.join("a-retired/SKILL.md");
        std::fs::remove_file(&high).unwrap();
        std::fs::remove_file(&low).unwrap();
        let params = ParamValues::new();
        let check_strict = || {
            let error = sources.companions(owner, unit, false).unwrap_err();
            assert_invalid_companion(&error, &high, NESTED_SKILL_ERROR);
            assert_eq!(sources.logical_path(&marked), None);
            assert_eq!(sources.logical_path(&alias), None);
            let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &sources);
            assert_eq!(render(owner, &ctx).unwrap(), "Payload template.\n");
        };
        check_strict();

        let probe = sources.token_companion_probe(owner, unit);
        assert_nested_skill_errors(&probe.errors, &[&high, &low]);
        assert_eq!(
            probe.sources.logical_path(&marked).as_deref(),
            Some(Path::new("payload.txt"))
        );
        assert_eq!(
            probe.sources.logical_path(&alias).as_deref(),
            Some(Path::new("payload-template.txt"))
        );
        assert_eq!(probe.sources.logical_path(&neighbor), None);
        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [
                Path::new("m-readable/summary.md"),
                Path::new("payload##codex.txt")
            ]
        );
        let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
        assert!(is_raw_variant_include(&render(owner, &ctx).unwrap_err()));
        let summary = candidate(&probe.discovery, "m-readable/summary.md");
        let (bytes, _) = emitted(render_companion(owner, summary, &ctx).unwrap());
        assert_eq!(bytes, b"Independent template.\n");
        check_strict();

        let refreshed = SourceDiscovery::new(&project);
        assert!(refreshed.companions(owner, unit, false).is_ok());
        let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &refreshed);
        assert!(is_raw_variant_include(&render(owner, &ctx).unwrap_err()));
    }

    #[test]
    #[cfg(unix)]
    fn token_companion_probe_preserves_distinct_strict_walk_and_raw_include_errors() {
        use super::SourceDiscovery;
        use crate::compile::is_raw_variant_include;
        use std::os::unix::fs::symlink;

        let tree = tree("token-probe-dual-errors", "{% include 'bridge.txt' %}");
        tree.prose("skills/indexer/SKILL.md")
            .file(
                "skills/indexer/bridge##codex.txt",
                "Raw host-specific content.",
            )
            .file("skills/translate/nested/SKILL.md", "nested")
            .file("skills/translate/notes.md", "Usable sibling.");
        let root = tree.root().join("skills/translate");
        symlink("../indexer/bridge##codex.txt", root.join("bridge.txt")).unwrap();
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let sources = SourceDiscovery::new(&project);
        let params = ParamValues::new();
        let check_strict = || {
            let strict = sources.companions(owner, unit, true).unwrap_err();
            assert_invalid_companion(
                &strict,
                &root.join("nested/SKILL.md"),
                "nested SKILL.md in skill directory",
            );
            let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &sources);
            assert!(is_raw_variant_include(&render(owner, &ctx).unwrap_err()));
        };
        check_strict();
        let probe = sources.token_companion_probe(owner, unit);
        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [Path::new("notes.md")]
        );
        let [error] = probe.errors.as_slice() else {
            panic!(
                "unexpected dual-fixture discovery errors: {:?}",
                probe.errors
            );
        };
        assert_invalid_companion(
            error,
            &root.join("nested/SKILL.md"),
            "nested SKILL.md in skill directory",
        );
        let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
        assert!(is_raw_variant_include(&render(owner, &ctx).unwrap_err()));
        check_strict();
    }

    #[test]
    #[cfg(unix)]
    fn token_companion_probe_does_not_scan_unencodable_standalone_markdown() {
        use super::SourceDiscovery;
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let tree = tree(
            "token-probe-unencodable-markdown",
            "{% include 'a-include.md' %}",
        );
        tree.file("skills/translate/a-include.md", "Included by the owner.")
            .file("skills/translate/b-leaf.md", "Included by a companion.")
            .file(
                "skills/translate/m-unrelated.md",
                "{% include 'b-leaf.md' %}",
            )
            .file("skills/translate/z-readable.md", "Standalone Markdown.");
        let root = tree.root().join("skills/translate");
        let rejected = root.join(OsString::from_vec(b"rejected-\xff.md".to_vec()));
        if !created_non_utf8_entry(std::fs::write(&rejected, "{% include 'z-readable.md' %}")) {
            return;
        }
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let sources = SourceDiscovery::new(&project);
        let probe = sources.token_companion_probe(owner, unit);

        assert_invalid_companion(
            &sources.companions(owner, unit, true).unwrap_err(),
            &rejected,
            "companion path is not UTF-8",
        );
        let [encoding] = probe.errors.as_slice() else {
            panic!("unexpected probe errors: {:?}", probe.errors);
        };
        assert_invalid_companion(encoding, &rejected, "companion path is not UTF-8");
        assert!(probe.discovery.variants.errors.is_empty());
        assert_eq!(probe.sources.logical_path(&rejected), None);
        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [Path::new("m-unrelated.md"), Path::new("z-readable.md")]
        );
    }

    #[cfg(unix)]
    fn rejected_subtree_alias_tree(tag: &str) -> Tree {
        use std::os::unix::fs::symlink;

        let tree = tree(
            tag,
            "{% if false %}{% include 'm-nested/notes.md' %}{% endif %}Parent skill.",
        );
        tree.file("skills/translate/m-nested/SKILL.md", "Nested skill.")
            .file(
                "skills/translate/m-nested/notes.md",
                "{% include 'm-nested-safe.md' %}",
            )
            .file(
                "skills/translate/m-nested/0-child/guide.md",
                "Nested descendant.",
            )
            .file("skills/translate/m-nested-safe.md", "Independent sibling.");
        let root = tree.root().join("skills/translate");
        symlink("m-nested/notes.md", root.join("a-file-alias.md")).unwrap();
        symlink("m-nested/0-child", root.join("a-directory-alias")).unwrap();
        symlink("m-nested/0-child", root.join("z-directory-alias")).unwrap();
        symlink("m-nested-safe.md", root.join("z-safe-alias.md")).unwrap();
        symlink(
            "../../m-nested-safe.md",
            root.join("m-nested/0-child/outbound.md"),
        )
        .unwrap();
        symlink(
            "skills/translate/m-nested/0-child",
            tree.root().join("fragments"),
        )
        .unwrap();
        tree
    }

    #[test]
    #[cfg(unix)]
    fn token_companion_probe_prunes_aliases_to_a_rejected_nested_skill() {
        use super::SourceDiscovery;

        let tree = rejected_subtree_alias_tree("token-probe-rejected-subtree-aliases");
        let root = tree.root().join("skills/translate");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let sources = SourceDiscovery::new(&project);
        let probe = sources.token_companion_probe(owner, unit);

        let marker = root.join("m-nested/SKILL.md");
        assert_invalid_companion(
            &sources.companions(owner, unit, true).unwrap_err(),
            &marker,
            NESTED_SKILL_ERROR,
        );
        assert_nested_skill_errors(&probe.errors, &[&marker]);
        assert!(probe.discovery.variants.errors.is_empty());
        let safe_alias = Path::new("z-safe-alias.md");
        assert_eq!(
            probe
                .sources
                .logical_path(&root.join(safe_alias))
                .as_deref(),
            Some(safe_alias)
        );
        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [Path::new("m-nested-safe.md"), safe_alias]
        );
        for path in [
            "a-directory-alias/guide.md",
            "a-file-alias.md",
            "m-nested/0-child/guide.md",
            "m-nested/notes.md",
            "z-directory-alias/guide.md",
        ] {
            assert_eq!(probe.sources.logical_path(&root.join(path)), None, "{path}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn token_companion_probe_rejects_reached_templates_in_pruned_subtrees() {
        use super::{SourceDiscovery, is_rejected_companion_include};

        let tree = rejected_subtree_alias_tree("token-probe-rejected-template-loads");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let sources = SourceDiscovery::new(&project);
        let probe = sources.token_companion_probe(owner, unit);
        let params = ParamValues::new();
        let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
        let strict_ctx = RenderCtx::with_sources(unit, &CODEX, &params, &sources);
        assert_eq!(render(owner, &ctx).unwrap(), "Parent skill.");

        let mut caller = owner.clone();
        for path in [
            "m-nested/notes.md",
            "a-file-alias.md",
            "a-directory-alias/guide.md",
            "m-nested/0-child/outbound.md",
            "z-directory-alias/outbound.md",
            "fragments/guide.md",
        ] {
            caller.body = format!("{{% include '{path}' %}}");
            let error = render(&caller, &ctx).unwrap_err();
            assert!(is_rejected_companion_include(&error), "{path}: {error:?}");
            assert!(render(&caller, &strict_ctx).is_ok(), "{path}");
        }
        caller.body = "{% include 'z-safe-alias.md' %}".into();
        assert_eq!(render(&caller, &ctx).unwrap(), "Independent sibling.");
    }

    #[test]
    #[cfg(unix)]
    fn token_companion_probe_preserves_a_raw_claim_under_an_unencodable_directory() {
        use super::SourceDiscovery;
        use crate::compile::is_raw_variant_include;
        use std::ffi::OsString;
        use std::os::unix::{ffi::OsStringExt, fs::symlink};

        let tree = tree("token-probe-unencodable-raw", "{% include 'alias.txt' %}");
        tree.file("skills/translate/keep.md", "Independent sibling.");
        let root = tree.root().join("skills/translate");
        let directory = OsString::from_vec(b"raw-\xff".to_vec());
        let raw = Path::new(&directory).join("template##codex.txt");
        let rejected = root.join(&raw);
        if !created_non_utf8_entry(std::fs::create_dir(root.join(&directory))) {
            return;
        }
        std::fs::write(&rejected, "Raw marker: {{ host.id }}").unwrap();
        symlink(&raw, root.join("alias.txt")).unwrap();
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let sources = SourceDiscovery::new(&project);
        let params = ParamValues::new();

        assert_invalid_companion(
            &sources.companions(owner, unit, true).unwrap_err(),
            &rejected,
            "companion path is not UTF-8",
        );
        let strict_ctx = RenderCtx::with_sources(unit, &CODEX, &params, &sources);
        assert!(is_raw_variant_include(
            &render(owner, &strict_ctx).unwrap_err()
        ));

        let probe = sources.token_companion_probe(owner, unit);
        let [encoding] = probe.errors.as_slice() else {
            panic!("unexpected probe errors: {:?}", probe.errors);
        };
        assert_invalid_companion(encoding, &rejected, "companion path is not UTF-8");
        assert!(probe.discovery.variants.errors.is_empty());
        assert_eq!(probe.sources.logical_path(&rejected), None);
        let alias = Path::new("alias.txt");
        assert_eq!(
            probe.sources.logical_path(&root.join(alias)).as_deref(),
            Some(alias)
        );
        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [Path::new("keep.md")]
        );
        let probe_ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
        let error = render(owner, &probe_ctx).expect_err("probe rendered a raw variant alias");
        assert!(is_raw_variant_include(&error), "{error:?}");
        assert!(error_chain(&error).contains("raw variant templates: `alias.txt`"));
    }

    #[test]
    fn token_companion_probe_reports_a_malformed_rejected_directory_once() {
        use super::SourceDiscovery;

        let tree = tree("token-probe-rejected-variant-directory", "Parent skill.");
        tree.file(
            "skills/translate/invalid##codex/0-before.txt",
            "Unqualified descendant.",
        )
        .file(
            "skills/translate/invalid##codex/0-queued/child.txt",
            "Unqualified nested descendant.",
        )
        .file("skills/translate/invalid##codex/SKILL.md", "Nested skill.")
        .file("skills/translate/keep.md", "Independent sibling.");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let root = owner.source_path.parent().unwrap();
        let sources = SourceDiscovery::new(&project);
        let probe = sources.token_companion_probe(owner, unit);

        let marker = root.join("invalid##codex/SKILL.md");
        assert_invalid_companion(
            &sources.companions(owner, unit, true).unwrap_err(),
            &marker,
            NESTED_SKILL_ERROR,
        );
        assert_nested_skill_errors(&probe.errors, &[&marker]);
        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [Path::new("keep.md")]
        );
        assert!(probe.sources.member(&root.join("keep.md")).is_some());
        for path in ["0-before.txt", "0-queued/child.txt"] {
            let authored = root.join("invalid##codex").join(path);
            assert!(probe.sources.member(&authored).is_none(), "{authored:?}");
        }
        let [variant] = probe.discovery.variants.errors.as_slice() else {
            panic!(
                "expected one malformed directory error, got {:?}",
                probe.discovery.variants.errors
            );
        };
        assert_eq!(variant.authored, Path::new("invalid##codex"));
        assert_eq!(
            variant.reason,
            "variant markers are only allowed in file names"
        );
    }
    // END D13 TOKEN COMPANION PROBE DISCOVERY FIXTURES

    // BEGIN SGO-175 TEMPLATE IMPORTS TESTS
    #[test]
    fn omitted_companion_skips_template_imports() {
        let tree = Tree::new(
            "companion-template-imports-omitted",
            concat!(
                "parameters:\n  flag:\n    type: bool\n    default: false\n",
                "template_imports:\n  - {from: fragments/h.j2, names: [helper]}\n",
            ),
        );
        tree.file("fragments/h.j2", "{% set helper = \"x\" %}")
            .file(
                "skills/translate/SKILL.md",
                "---\nname: translate\ndescription: Translate.\n---\nPlain",
            )
            .file(
                "skills/translate/phases/gated.md",
                "---\nwhen: params.flag\n---\nOn",
            );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let file = candidate(&discovery, "phases/gated.md");
        let defaults = resolve(&unit.info().parameters, &[]).unwrap();
        let context = RenderCtx::for_unit(unit, &CODEX, &defaults);
        assert!(matches!(
            render_companion(owner, file, &context).unwrap(),
            CompanionRender::Omitted { when } if when == "params.flag"
        ));
        // Once the companion is active, the non-callable helper must fail its render.
        let overrides = [("flag".into(), "true".into())];
        let params = resolve(&unit.info().parameters, &overrides).unwrap();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        match render_companion(owner, file, &context) {
            Err(WeftError::Render { source, .. }) => {
                assert_eq!(source.kind(), ErrorKind::InvalidOperation, "{source:?}");
                assert_eq!(
                    source.detail(),
                    Some("template_imports[0]: `helper` from `fragments/h.j2` is not callable")
                );
            },
            Err(other) => panic!("expected a render error, got {other:?}"),
            Ok(_) => panic!("an active companion must evaluate the declared module"),
        }
    }
    // END SGO-175 TEMPLATE IMPORTS TESTS
}
