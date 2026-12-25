//! Subagent dispatches that must be declared by the plugin.

use crate::context::CheckedFile;
use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::hosts::rules::{WLP016, WLX007};
use crate::paths::normalize_from;
use crate::paths::path_prefix_matches;
use crate::rules::plain_files::{excluded, plain_metadata};
use crate::rules::plugins::HOST;
use crate::rules::plugins::model::{
    Manifest, Marketplace, MarketplaceEntry, Plugins, dependency, identifier, manifest_name,
    unique, warning,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use yaml_serde::Value as Yaml;

impl Plugins<'_> {
    pub(crate) fn dispatch(&self, file: &CheckedFile, findings: &mut Vec<Finding>) {
        let caller_root = self.ctx.discovery.plugin_root(HOST, &file.rel);
        let caller_market = caller_root.and_then(|root| self.location(root));
        let caller_manifest = caller_root.and_then(|root| self.manifests.get(root));
        let mut missing_dependencies = BTreeSet::new();
        for (reference, line) in dispatches(file) {
            let (namespace, agent) = reference.split_once(':').expect("scoped dispatch");
            let target = self.namespace(caller_root, caller_market.map(|pair| pair.0), namespace);
            if let Some((identity, target_root)) = target {
                let different_plugin = caller_root.is_some_and(|root| Some(root) != target_root);
                let same_market = caller_market.is_some()
                    || (self.ctx.virtual_assets.is_some()
                        && self.ctx.compiler_plugins.contains_key(identity));
                if different_plugin
                    && same_market
                    && self.missing_declaration(caller_manifest, caller_market, identity)
                {
                    if missing_dependencies.insert(identity.to_owned()) {
                        findings.push(warning(
                            &WLP016, &file.rel,
                            format!("Dispatch to `{reference}` requires a dependency on plugin `{identity}`"),
                        ).at(line, None));
                    }
                    continue;
                }
                if self.local_availability(caller_market.map(|pair| pair.0), identity)
                    != Some(false)
                    && target_root.is_some_and(|root| self.agent_missing(root, agent))
                {
                    findings.push(warning(
                        &WLX007, &file.rel,
                        format!("Dispatch names unknown agent `{reference}` in local plugin `{identity}`"),
                    ).at(line, None));
                }
            }
        }
    }

    pub(crate) fn namespace<'b>(
        &'b self,
        caller_root: Option<&'b str>,
        market: Option<&'b Marketplace<'_>>,
        name: &'b str,
    ) -> Option<(&'b str, Option<&'b str>)> {
        if let Some(market) = market {
            let mut matches = market.entries.iter().filter_map(|entry| {
                let root = entry.root.as_deref()?;
                let manifest = self.manifests.get(root);
                let namespace = manifest.and_then(manifest_name).unwrap_or(&entry.name);
                (namespace == name).then_some((entry.name.as_str(), Some(root)))
            });
            if let Some(first) = matches.next() {
                return matches.next().is_none().then_some(first);
            }
            return self
                .ctx
                .compiler_plugins
                .contains_key(name)
                .then_some((name, None));
        }
        if self.ctx.virtual_assets.is_some() {
            let local = unique(self.manifests.iter().filter_map(|(&root, manifest)| {
                (manifest_name(manifest) == Some(name)).then_some(root)
            }));
            if local.is_some() || self.ctx.compiler_plugins.contains_key(name) {
                return Some((name, local));
            }
        }
        // In a project the only proven standalone namespace is the caller's own.
        let root = caller_root?;
        (self.manifests.get(root).and_then(manifest_name) == Some(name))
            .then_some((name, Some(root)))
    }

    fn missing_declaration(
        &self,
        manifest: Option<&Manifest<'_>>,
        location: Option<(&Marketplace<'_>, &MarketplaceEntry)>,
        target: &str,
    ) -> bool {
        let from_manifest = manifest.and_then(|manifest| manifest.data.get("dependencies"));
        let from_market = location.and_then(|(_, entry)| entry.data.get("dependencies"));
        if from_manifest.is_some() && from_market.is_some() {
            return false;
        }
        let Some(raw) = from_manifest.or(from_market) else {
            return true;
        };
        let Some(values) = raw.as_array() else {
            return false;
        };
        let market = location
            .map(|(market, _)| market.name.as_str())
            .or(self.ctx.compiler_marketplace.as_deref());
        values.iter().all(|value| {
            dependency(value).is_some_and(|dependency| {
                dependency.name != target
                    || (dependency.marketplace.is_some()
                        && market.is_some()
                        && dependency.marketplace != market)
            })
        })
    }

    fn agent_missing(&self, root: &str, name: &str) -> bool {
        if self
            .manifests
            .get(root)
            .is_some_and(|manifest| manifest.data.get("agents").is_some())
            || self
                .location(root)
                .is_some_and(|(_, entry)| entry.data.get("agents").is_some())
        {
            return false;
        }
        let prefix = normalize_from(root, "agents").expect("literal agents folder");
        let mut present = BTreeSet::new();
        for file in self.ctx.files.iter().filter(|file| {
            file.kind == FileKind::ClaudeSubagent
                && self.ctx.host_reads(HOST, file)
                && self.ctx.discovery.plugin_root(HOST, &file.rel) == Some(root)
        }) {
            let agent = match file.frontmatter.as_ref() {
                Some(frontmatter) => frontmatter
                    .mapping
                    .as_ref()
                    .and_then(|values| values.get("name"))
                    .and_then(Yaml::as_str),
                None => None,
            };
            if agent == Some(name) || agent.is_none() {
                return false;
            }
            present.insert(file.rel.as_str());
        }
        if let Some(assets) = &self.ctx.virtual_assets {
            return !assets.iter().any(|(path, asset)| {
                asset.contents.is_none() && path_prefix_matches(path, &prefix)
            });
        }
        if excluded(self.ctx, &prefix) {
            return false;
        }
        let relative = Path::new(&prefix);
        match plain_metadata(&self.ctx.root, relative) {
            Ok(None) => return true,
            Ok(Some(metadata)) if metadata.is_dir() => {},
            _ => return false,
        }
        fs::read_dir(self.ctx.root.join(relative)).is_ok_and(|children| {
            children.into_iter().all(|child| {
                child.is_ok_and(|child| {
                    let filename = child.file_name();
                    let Some(filename) = filename.to_str() else {
                        return false;
                    };
                    Path::new(filename)
                        .extension()
                        .and_then(|extension| extension.to_str())
                        != Some("md")
                        || present.contains(format!("{prefix}/{filename}").as_str())
                })
            })
        })
    }
}

fn scoped_dispatch(value: &str) -> Option<&str> {
    let (namespace, name) = value.split_once(':')?;
    (identifier(namespace) && identifier(name)).then_some(value)
}

fn tool_dispatches(value: &str) -> impl Iterator<Item = &str> {
    value.split([',', ' ', '\t', '\n']).filter_map(|tool| {
        let reference = tool
            .strip_prefix("Agent(")
            .or_else(|| tool.strip_prefix("Task("))?
            .strip_suffix(')')?;
        scoped_dispatch(reference)
    })
}

pub(crate) fn dispatches(file: &CheckedFile) -> BTreeMap<String, Option<usize>> {
    let mut references = BTreeMap::new();
    if let Some(frontmatter) = &file.frontmatter {
        let Some(mapping) = &frontmatter.mapping else {
            return references;
        };
        let fields: &[&str] = match file.kind {
            FileKind::ClaudeSubagent => &["tools"],
            FileKind::ClaudeSkill | FileKind::ClaudeCommand => &["allowed-tools"],
            _ => &[],
        };
        for field in fields {
            let Some(value) = mapping.get(field) else {
                continue;
            };
            let values = value
                .as_sequence()
                .map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
            for reference in values
                .iter()
                .filter_map(Yaml::as_str)
                .flat_map(tool_dispatches)
            {
                references.insert(reference.to_owned(), frontmatter.key_line(field));
            }
        }
        let agent = mapping
            .get("agent")
            .and_then(Yaml::as_str)
            .and_then(scoped_dispatch);
        if let Some(reference) =
            agent.filter(|_| mapping.get("context").and_then(Yaml::as_str) == Some("fork"))
        {
            references.insert(reference.to_owned(), frontmatter.key_line("agent"));
        }
    }
    dispatch_body(file, &mut references);
    references
}

fn dispatch_body(file: &CheckedFile, references: &mut BTreeMap<String, Option<usize>>) {
    let body_start = file.frontmatter.as_ref().map_or(0, |frontmatter| {
        frontmatter.start_line + frontmatter.raw.lines().count()
    });
    let mut example = None::<(char, usize, String)>;
    for (index, line) in file.contents.lines().enumerate().skip(body_start) {
        let line = line.trim();
        if let Some((delimiter, start, contents)) = &mut example {
            if line.len() >= 3 && line.chars().all(|character| character == *delimiter) {
                if let Some(reference) = json_dispatch(contents) {
                    references.entry(reference).or_insert(Some(*start));
                }
                example = None;
            } else {
                contents.push_str(line);
                contents.push('\n');
            }
            continue;
        }
        if let Some(delimiter) =
            line.strip_suffix("json")
                .and_then(|fence| match fence.trim_end() {
                    "```" => Some('`'),
                    "~~~" => Some('~'),
                    _ => None,
                })
        {
            example = Some((delimiter, index + 1, String::new()));
            continue;
        }
        for code in line.split('`').skip(1).step_by(2) {
            for reference in tool_dispatches(code) {
                references
                    .entry(reference.to_owned())
                    .or_insert(Some(index + 1));
            }
        }
    }
}

fn json_dispatch(contents: &str) -> Option<String> {
    let data: Value = serde_json::from_str(contents).ok()?;
    let tool = data.get("tool").or_else(|| data.get("name"))?.as_str()?;
    if !matches!(tool, "Agent" | "Task") {
        return None;
    }
    let input = data.get("input").unwrap_or(&data);
    scoped_dispatch(input.get("subagent_type")?.as_str()?).map(str::to_owned)
}
