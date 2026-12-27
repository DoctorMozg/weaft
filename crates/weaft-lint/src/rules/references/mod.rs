//! Local artifact references in prose resolved against the scanned tree.

mod paths;

use crate::context::Context;
use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::hosts::rules::WLX006;
use crate::hosts::{HostCapabilities, host_capabilities};
use crate::markdown::blocks::{Markdown, ProseLine};
use crate::rules::content::examples::{SKILL, example, prompt, spec};
use crate::rules::content::fields::reported;
use crate::rules::content::is_skill;
use crate::rules::references::paths::{ReferenceRoot, concrete_path, prose_references, rooted};
use crate::spec::RuleSpec;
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
    pub(crate) kind: FileKind,
}

impl PathCheck<'_> {
    pub(crate) fn check(
        &self,
        host: Option<&'static str>,
        prose: &[ProseLine<'_>],
        out: &mut Vec<Finding>,
    ) {
        let plugin = host.and_then(|host| self.ctx.discovery.plugin_root(host, self.path));
        let directory = parent_path(self.path);
        let skill = is_skill(self.kind);
        let compiled_host = host
            .filter(|_| {
                (skill || self.kind == FileKind::CursorRule) && self.ctx.evidence.is_compiled()
            })
            .and_then(host_capabilities);
        for (line, target) in prose_references(prose) {
            if let Some(message) = compiled_host.and_then(|host| unsupported_root(host, target)) {
                out.push(reported(&WLX006, self.path, host, Some(line), message));
                continue;
            }
            let (base, bound, relative) = match rooted(target) {
                Some((_, ReferenceRoot::Skill, path)) if skill => (directory, directory, path),
                Some((_, ReferenceRoot::Plugin, path)) if plugin.is_some() => {
                    let root = plugin.unwrap_or_default();
                    (root, root, path)
                },
                Some((_, ReferenceRoot::Project, path))
                    if plugin.is_none() && !self.ctx.evidence.is_compiled() =>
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
            let mut finding = reported(&WLX006, self.path, host, Some(line), message);
            finding.missing_reference = missing_reference;
            out.push(finding);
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
        if let Some(compiled) = self.ctx.evidence.compiled() {
            return if compiled.paths.iter().any(|entry| within(entry, &path)) {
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

fn unsupported_root(host: &HostCapabilities, target: &str) -> Option<String> {
    let (prefix, root, path) = rooted(target)?;
    let marker = prefix.strip_suffix('/')?;
    // Angle-bracket markers describe logical locations, independent of host variables.
    if !marker.starts_with("${") {
        return None;
    }
    let runtime = match root {
        ReferenceRoot::Skill => host.operations.locations.skill_dir_runtime,
        ReferenceRoot::Plugin => host.operations.locations.plugin_root_runtime,
        ReferenceRoot::Project => return None,
    };
    (runtime != Some(marker) && concrete_path(path).is_some()).then(|| {
        format!("Local artifact reference `{target}` uses runtime root `{marker}`, which this host does not provide")
    })
}

pub(crate) fn rendered_skill_paths(
    host: &HostCapabilities,
    path: &str,
    body: &str,
    inline_without_companions: bool,
) -> Vec<Finding> {
    let markdown = Markdown::read_body(body, 1);
    prose_references(&markdown.prose)
        .filter_map(|(line, target)| {
            let message = unsupported_root(host, target).or_else(|| {
                if !inline_without_companions {
                    return None;
                }
                let relative = match rooted(target) {
                    Some((_, ReferenceRoot::Skill, path)) => path,
                    Some(_) => return None,
                    None => target,
                };
                let path = concrete_path(relative)?;
                let path = crate::paths::normalize_from("", &path)?;
                (!path.is_empty()).then(|| {
                    format!("Local artifact reference `{target}` has no companion file in the inline skill")
                })
            })?;
            Some(reported(&WLX006, path, Some(host.id), Some(line), message))
        })
        .collect()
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
