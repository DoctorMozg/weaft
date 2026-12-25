//! Local artifact references in prose resolved against the scanned tree.

mod paths;

use crate::context::Context;
use crate::finding::Finding;
use crate::hosts::rules::WLX006;
use crate::markdown::blocks::ProseLine;
use crate::rules::content::examples::{SKILL, example, prompt, spec};
use crate::rules::content::fields::reported;
use crate::rules::references::paths::{
    ROOT_MARKERS, ReferenceRoot, concrete_path, has_elision, link_definition,
    markdown_reference_labels, prose_paths,
};
use crate::spec::RuleSpec;
use std::collections::BTreeSet;
use std::io::ErrorKind;

pub(crate) const SPECS: &[RuleSpec] = &[spec!(
    WLX006,
    Recommendation,
    &[],
    "https://spec.commonmark.org/0.31.2/#link-destination",
    "A literal Markdown link or root-relative artifact reference is absent or escapes its known root.",
    example(&[(SKILL, prompt!("", "See [notes](#notes)."))]),
    example(&[(SKILL, prompt!("", "See [notes](./references/missing.md)."))])
)];

pub(crate) struct PathCheck<'a> {
    pub(crate) ctx: &'a Context,
    pub(crate) path: &'a str,
    pub(crate) skill: bool,
}

impl PathCheck<'_> {
    pub(crate) fn check(
        &self,
        host: Option<&'static str>,
        prose: &[ProseLine<'_>],
        out: &mut Vec<Finding>,
    ) {
        let mut seen = BTreeSet::new();
        let plugin = host.and_then(|host| self.ctx.discovery.plugin_root(host, self.path));
        let directory = parent_path(self.path);
        let reference_labels = markdown_reference_labels(prose);
        for line in prose {
            let definition = link_definition(&line.text)
                .filter(|(label, _)| reference_labels.contains(label))
                .map(|(_, path)| path)
                .filter(|path| !has_elision(path));
            for target in prose_paths(&line.text).into_iter().chain(definition) {
                if !seen.insert(target) {
                    continue;
                }
                let (base, bound, relative) =
                    match ROOT_MARKERS.iter().find_map(|(prefix, root)| {
                        target.strip_prefix(prefix).map(|path| (*root, path))
                    }) {
                        Some((ReferenceRoot::Skill, path)) if self.skill => {
                            (directory, directory, path)
                        },
                        Some((ReferenceRoot::Plugin, path)) if plugin.is_some() => {
                            let root = plugin.unwrap_or_default();
                            (root, root, path)
                        },
                        Some((ReferenceRoot::Project, path))
                            if plugin.is_none() && self.ctx.virtual_assets.is_none() =>
                        {
                            ("", "", path)
                        },
                        Some(_) => continue,
                        None => (directory, plugin.unwrap_or_default(), target),
                    };
                let Some(relative) = concrete_path(relative) else {
                    continue;
                };
                let evidence = self.resolve_asset(base, bound, &relative);
                let (message, missing_reference) = match evidence {
                    AssetStatus::Missing(path) => (
                        format!("Local artifact reference `{target}` does not exist"),
                        Some(path),
                    ),
                    AssetStatus::Escapes => (
                        format!("Local artifact reference `{target}` escapes its known root"),
                        None,
                    ),
                    AssetStatus::Present | AssetStatus::Unknown => continue,
                };
                let mut finding = reported(&WLX006, self.path, host, Some(line.number), message);
                finding.missing_reference = missing_reference;
                out.push(finding);
            }
        }
    }

    fn resolve_asset(&self, base: &str, bound: &str, relative: &str) -> AssetStatus {
        let joined = if base.is_empty() {
            relative.to_owned()
        } else {
            format!("{base}/{relative}")
        };
        let Some(path) = crate::paths::normalize_from("", &joined) else {
            return AssetStatus::Escapes;
        };
        if !within(&path, bound) {
            return AssetStatus::Escapes;
        }
        if self
            .ctx
            .config
            .exclude
            .iter()
            .any(|excluded| crate::paths::path_prefix_matches(&path, excluded))
        {
            return AssetStatus::Unknown;
        }
        if self.ctx.virtual_assets.is_some() {
            return if self
                .ctx
                .virtual_paths
                .iter()
                .any(|entry| within(entry, &path))
            {
                AssetStatus::Present
            } else {
                AssetStatus::Missing(path)
            };
        }
        let Ok(root) = self.ctx.root.canonicalize() else {
            return AssetStatus::Unknown;
        };
        let mut current = root.clone();
        for part in path.split('/').filter(|part| !part.is_empty()) {
            current.push(part);
            current = match current.canonicalize() {
                Ok(resolved) if resolved.starts_with(&root) => resolved,
                Ok(_) => return AssetStatus::Escapes,
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return AssetStatus::Missing(path);
                },
                Err(_) => return AssetStatus::Unknown,
            };
        }
        AssetStatus::Present
    }
}

enum AssetStatus {
    Missing(String),
    Escapes,
    Present,
    Unknown,
}

pub(crate) fn parent_path(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

pub(crate) fn within(path: &str, root: &str) -> bool {
    root.is_empty()
        || path == root
        || path
            .strip_prefix(root)
            .is_some_and(|suffix| suffix.starts_with('/'))
}
