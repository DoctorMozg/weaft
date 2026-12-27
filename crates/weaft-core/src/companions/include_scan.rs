//! The static scan that finds which companions a skill's templates include.

use super::discovery::SourceDiscovery;
use crate::fs::{CompanionFile, safe_join};
use crate::ir::Artifact;
use crate::source_text::frontmatter::{companion_header, declares_when, leading_frontmatter};
use crate::source_text::template_tags::{Blocks, literal_name, split_tag};
use crate::template_imports::ASK_NAME;
use crate::variants::{VariantInventory, markdown};
use minijinja::Environment;
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use weaft_hosts::variants::variant_path;

pub(super) struct IncludeScan<'a> {
    pub(super) root: &'a Path,
    pub(super) canonical_unit: &'a Path,
    pub(super) fragments: &'a VariantInventory<PathBuf>,
    /// Manifest-declared fragments, which every body reaches through its binding prelude.
    pub(super) declared: &'a [String],
    pub(super) files: &'a [CompanionFile],
    pub(super) sources: &'a SourceDiscovery,
}

pub(super) type DynamicSites = BTreeSet<(PathBuf, Reverse<usize>, String)>;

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
            return family
                .values()
                .filter(|path| !self.sources.is_literal_markdown(path))
                .map(|path| (path.clone(), true))
                .collect();
        }
        if self.sources.is_literal_markdown(&local) {
            return Vec::new();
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
        if self.sources.is_literal_markdown(path) {
            return None;
        }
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

    pub(super) fn inventory(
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
        let mut pending = VecDeque::new();
        let owner_renders = !self.sources.is_literal_markdown(&owner.source_path);
        if owner_renders {
            pending.push_back((owner.source_path.clone(), TemplateSource::Standalone, false));
        }
        let companions = self.files.iter().map(|file| &file.authored).filter(|path| {
            markdown(path) && !self.sources.is_literal_markdown(path) && standalone(path)
        });
        if owner_renders || companions.clone().next().is_some() {
            pending.extend(
                self.declared
                    .iter()
                    .flat_map(|name| self.targets(name))
                    .map(|(path, _)| (path, TemplateSource::Reached, false)),
            );
        }
        pending.extend(companions.map(|path| (path.clone(), TemplateSource::Standalone, false)));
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
