//! Claude plugin identity, dependency, version and link checks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Component, Path};

use serde_json::Value;
use serde_yaml_ng::Value as Yaml;

use crate::config::path_prefix_matches;
use crate::context::{CheckedFile, Context};
use crate::discovery::{FileKind, normalize_from};
use crate::finding::{Finding, Severity};
use crate::hosts::rules::{Rule, WLP016, WLP017, WLP018, WLX007};
use crate::spec::{Basis, Example, RuleSpec};

const HOST: &str = "claude-code";
const MANIFEST: &str = ".claude-plugin/plugin.json";
const MARKET: &str = ".claude-plugin/marketplace.json";
const CHECKED: &str = "2026-12-13";
const SAMPLE: &str = "plugins/sample/.claude-plugin/plugin.json";
const SAMPLE_BODY: &str = r#"{"name":"sample","version":"2.0.0"}"#;
const SAMPLE_MARKET: &str = r#"{"name":"fixture","owner":{"name":"Fixture"},"plugins":[{"name":"sample","source":"./plugins/sample","version":"2.0.0"}]}"#;

pub const SPECS: &[RuleSpec] = &[
    RuleSpec {
        rule: &WLX007,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A literal Claude dispatch names a missing agent in a locally evidenced plugin namespace.",
        hosts: &[HOST],
        source: "https://code.claude.com/docs/en/sub-agents",
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[
                (SAMPLE, SAMPLE_BODY),
                (
                    "plugins/sample/agents/check.md",
                    "---\nname: check\ndescription: Checks files\ntools: ['Agent(sample:check)']\n---\nReview the files.\n",
                ),
            ],
            config: "",
        },
        fail: Example {
            files: &[
                (SAMPLE, SAMPLE_BODY),
                (
                    "plugins/sample/agents/check.md",
                    "---\nname: check\ndescription: Checks files\ntools: ['Agent(sample:missing)']\n---\nReview the files.\n",
                ),
            ],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLP016,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A Claude plugin dispatches to a sibling absent from its dependency declarations, or a declared local dependency is provably unavailable.",
        hosts: &[HOST],
        source: "https://code.claude.com/docs/en/plugins/dependencies",
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(MARKET, SAMPLE_MARKET), (SAMPLE, SAMPLE_BODY)],
            config: "",
        },
        fail: Example {
            files: &[
                (MARKET, SAMPLE_MARKET),
                (SAMPLE, r#"{"name":"sample","dependencies":["missing"]}"#),
            ],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLP017,
        basis: Basis::Hard,
        default: Severity::Warning,
        trigger: "A plugin symlink is broken or a Claude marketplace link resolves outside the copied marketplace boundary.",
        hosts: &[HOST, "cursor", "codex"],
        source: "https://code.claude.com/docs/en/plugins/host-marketplace#share-files-within-a-marketplace-with-symlinks",
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[
                (MARKET, SAMPLE_MARKET),
                (SAMPLE, SAMPLE_BODY),
                ("shared/note.md", "# Shared note\n"),
            ],
            config: "",
        },
        fail: Example {
            files: &[(MARKET, SAMPLE_MARKET), (SAMPLE, SAMPLE_BODY)],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLP018,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A local Claude marketplace entry and its plugin manifest disagree on the version. The authoring profile also checks the marketplace-wide version convention.",
        hosts: &[HOST],
        source: "https://code.claude.com/docs/en/plugins/marketplace-reference#plugin-entries",
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(MARKET, SAMPLE_MARKET), (SAMPLE, SAMPLE_BODY)],
            config: "",
        },
        fail: Example {
            files: &[
                (MARKET, SAMPLE_MARKET),
                (SAMPLE, r#"{"name":"sample","version":"1.0.0"}"#),
            ],
            config: "",
        },
    },
];

struct Manifest<'a> {
    file: &'a CheckedFile,
    data: Value,
}

struct Marketplace<'a> {
    file: &'a CheckedFile,
    root: &'a str,
    name: String,
    version: Option<String>,
    entries: Vec<MarketplaceEntry>,
    complete: bool,
}

struct MarketplaceEntry {
    name: String,
    root: Option<String>,
    data: Value,
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct Dependency<'a> {
    name: &'a str,
    marketplace: Option<&'a str>,
}

struct Plugins<'a> {
    ctx: &'a Context,
    manifests: BTreeMap<&'a str, Manifest<'a>>,
    markets: Vec<Marketplace<'a>>,
}

impl<'a> Plugins<'a> {
    fn collect(ctx: &'a Context) -> Self {
        let mut manifests = BTreeMap::new();
        let mut markets = Vec::new();
        for file in ctx.files.iter().filter(|file| ctx.host_reads(HOST, file)) {
            match file.kind {
                FileKind::PluginManifest => {
                    let Some(root) = layout_root(&file.rel, MANIFEST) else {
                        continue;
                    };
                    if let Ok(data @ Value::Object(_)) = serde_json::from_str(&file.contents) {
                        manifests.insert(root, Manifest { file, data });
                    }
                },
                FileKind::MarketplaceManifest => {
                    if let Some(market) = Marketplace::parse(file) {
                        markets.push(market);
                    }
                },
                _ => {},
            }
        }
        Self {
            ctx,
            manifests,
            markets,
        }
    }

    fn location(&self, root: &str) -> Option<(&Marketplace<'_>, &MarketplaceEntry)> {
        unique(self.markets.iter().flat_map(|market| {
            market.entries.iter().filter_map(move |entry| {
                (entry.root.as_deref() == Some(root)).then_some((market, entry))
            })
        }))
    }

    fn local_availability(&self, market: Option<&Marketplace<'_>>, name: &str) -> Option<bool> {
        if self.ctx.virtual_assets.is_some() {
            return self
                .ctx
                .compiler_plugins
                .get(name)
                .copied()
                .unwrap_or_else(|| {
                    (market.is_some() || self.ctx.compiler_marketplace.is_some()).then_some(false)
                });
        }
        let market = market?;
        let mut matches = market.entries.iter().filter(|entry| entry.name == name);
        let Some(entry) = matches.next() else {
            return market.complete.then_some(false);
        };
        if matches.next().is_some() {
            return None;
        }
        let root = entry.root.as_deref()?;
        match plain_metadata(&self.ctx.root, Path::new(root)) {
            Ok(Some(metadata)) => Some(metadata.is_dir()),
            Ok(None) => Some(false),
            Err(_) => None,
        }
    }

    fn declared(&self, findings: &mut Vec<Finding>) {
        for (root, manifest) in &self.manifests {
            let market = self.location(root).map(|(market, _)| market);
            if market.is_none() && self.ctx.virtual_assets.is_none() {
                continue;
            }
            self.check_declarations(manifest.file, &manifest.data, market, findings);
        }
        for market in &self.markets {
            for entry in &market.entries {
                if entry.root.is_some()
                    && unique(
                        market
                            .entries
                            .iter()
                            .filter(|candidate| candidate.name == entry.name),
                    )
                    .is_some()
                {
                    self.check_declarations(market.file, &entry.data, Some(market), findings);
                }
                self.version(market, entry, findings);
            }
        }
    }

    fn check_declarations(
        &self,
        file: &CheckedFile,
        data: &Value,
        market: Option<&Marketplace<'_>>,
        findings: &mut Vec<Finding>,
    ) {
        let Some(values) = data.get("dependencies").and_then(Value::as_array) else {
            return;
        };
        let marketplace = market
            .map(|market| market.name.as_str())
            .or(self.ctx.compiler_marketplace.as_deref());
        let local: BTreeSet<_> = values
            .iter()
            .filter_map(dependency)
            .filter(|dependency| {
                dependency.marketplace.is_none() || dependency.marketplace == marketplace
            })
            .map(|dependency| dependency.name)
            .collect();
        for name in local {
            if self.local_availability(market, name) == Some(false) {
                let owner = data.get("name").and_then(Value::as_str).unwrap_or("plugin");
                findings.push(warning(
                    &WLP016,
                    &file.rel,
                    format!(
                        "Plugin `{owner}` declares local dependency `{name}`, which is unavailable"
                    ),
                ));
            }
        }
    }

    fn version(
        &self,
        market: &Marketplace<'_>,
        entry: &MarketplaceEntry,
        findings: &mut Vec<Finding>,
    ) {
        let Some(manifest) = entry
            .root
            .as_deref()
            .and_then(|root| self.manifests.get(root))
        else {
            return;
        };
        let Some(manifest_version) = version(&manifest.data) else {
            return;
        };
        let entry_version = version(&entry.data);
        let other = entry_version
            .filter(|entry_version| *entry_version != manifest_version)
            .map(|version| ("marketplace entry", version))
            .or_else(|| {
                if self.ctx.profiles.contains("authoring")
                    && entry_version.is_none_or(|version| version == manifest_version)
                {
                    market
                        .version
                        .as_deref()
                        .filter(|version| *version != manifest_version)
                        .map(|version| ("marketplace-wide metadata", version))
                } else {
                    None
                }
            });
        if let Some((location, other_version)) = other {
            findings.push(warning(
                &WLP018, &manifest.file.rel,
                format!("Plugin `{}` declares version `{manifest_version}` in its manifest and `{other_version}` in {location}", entry.name),
            ));
        }
    }

    fn dispatch(&self, file: &CheckedFile, findings: &mut Vec<Finding>) {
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

    fn namespace<'b>(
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

impl<'a> Marketplace<'a> {
    fn parse(file: &'a CheckedFile) -> Option<Self> {
        let root = layout_root(&file.rel, MARKET)?;
        let data: Value = serde_json::from_str(&file.contents).ok()?;
        let name = data.get("name").and_then(Value::as_str)?.to_owned();
        let entries = data.get("plugins").and_then(Value::as_array)?;
        let parsed: Vec<_> = entries
            .iter()
            .filter_map(|entry| {
                let name = entry.get("name")?.as_str()?.to_owned();
                let source = entry.get("source")?;
                let root = source.as_str().and_then(|source| {
                    if (source == "." || source.starts_with("./"))
                        && !source.split('/').any(|part| part == "..")
                    {
                        normalize_from(root, source)
                    } else {
                        None
                    }
                });
                Some(MarketplaceEntry {
                    name,
                    root,
                    data: entry.clone(),
                })
            })
            .collect();
        let version = version(&data)
            .or_else(|| data.get("metadata").and_then(version))
            .map(str::to_owned);
        Some(Self {
            file,
            root,
            name,
            version,
            complete: parsed.len() == entries.len(),
            entries: parsed,
        })
    }
}

fn unique<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next()?;
    items.next().is_none().then_some(first)
}

fn layout_root<'a>(path: &'a str, layout: &str) -> Option<&'a str> {
    let root = path.strip_suffix(layout)?;
    if root.is_empty() {
        Some(root)
    } else {
        root.strip_suffix('/')
    }
}

fn manifest_name<'a>(manifest: &'a Manifest<'_>) -> Option<&'a str> {
    manifest.data.get("name").and_then(Value::as_str)
}

fn version(value: &Value) -> Option<&str> {
    value
        .get("version")
        .and_then(Value::as_str)
        .filter(|version| !version.is_empty())
}

fn dependency(value: &Value) -> Option<Dependency<'_>> {
    let (name, marketplace) = if let Some(text) = value.as_str() {
        text.split_once('@')
            .map_or((text, None), |(name, market)| (name, Some(market)))
    } else {
        let namespace = match value.get("marketplace") {
            Some(value) => Some(value.as_str()?),
            None => None,
        };
        (value.get("name")?.as_str()?, namespace)
    };
    (identifier(name) && marketplace.is_none_or(identifier))
        .then_some(Dependency { name, marketplace })
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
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

fn dispatches(file: &CheckedFile) -> BTreeMap<String, Option<usize>> {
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

fn warning(rule: &'static Rule, path: &str, message: String) -> Finding {
    Finding::new(rule, Severity::Warning, path, message).for_host(HOST)
}

pub(super) fn excluded(ctx: &Context, relative: &str) -> bool {
    ctx.config
        .exclude
        .iter()
        .any(|pattern| path_prefix_matches(relative, pattern))
}

/// Reject redirected parents and leaves before reading any target metadata.
pub(super) fn plain_metadata(root: &Path, relative: &Path) -> io::Result<Option<Metadata>> {
    let mut path = root.to_path_buf();
    let mut result = fs::symlink_metadata(&path)?;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "path is not root relative",
            ));
        };
        if redirected(&result) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "path passes through a symlink",
            ));
        }
        path.push(name);
        match fs::symlink_metadata(&path) {
            Ok(metadata) => result = metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
    }
    if redirected(&result) {
        return Err(io::Error::new(ErrorKind::InvalidInput, "path is a symlink"));
    }
    Ok(Some(result))
}

fn redirected(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        metadata.is_symlink() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_symlink()
    }
}

pub(crate) fn check(ctx: &Context, findings: &mut Vec<Finding>) {
    let plugins = Plugins::collect(ctx);
    plugins.declared(findings);
    for file in ctx.files.iter().filter(|file| {
        ctx.host_reads(HOST, file)
            && matches!(
                file.kind,
                FileKind::ClaudeSubagent | FileKind::ClaudeSkill | FileKind::ClaudeCommand
            )
    }) {
        plugins.dispatch(file, findings);
    }
    plugins.links(findings);
}

impl Plugins<'_> {
    fn links(&self, findings: &mut Vec<Finding>) {
        if self.ctx.virtual_assets.is_some() {
            return;
        }
        for relative in self.ctx.discovery.symlinks() {
            let link = Path::new(relative);
            let Some(parent) = link.parent() else {
                continue;
            };
            if !plain_metadata(&self.ctx.root, parent).is_ok_and(|metadata| metadata.is_some()) {
                continue;
            }
            let Ok(target) = fs::read_link(self.ctx.root.join(link)) else {
                continue;
            };
            for host in [HOST, "cursor", "codex"] {
                if !self.ctx.hosts.contains(host) {
                    continue;
                }
                let Some(plugin) = self.ctx.discovery.plugin_root(host, relative) else {
                    continue;
                };
                let marketplace = if host == HOST {
                    self.location(plugin)
                        .map(|(market, _)| Path::new(market.root))
                } else {
                    None
                };
                let result = link_target(&self.ctx.root, parent, &target, marketplace);
                let message = match result {
                    LinkTarget::Missing => {
                        format!("Plugin symlink target `{}` is missing", target.display())
                    },
                    LinkTarget::Escapes => format!(
                        "Plugin symlink target `{}` is outside its marketplace copy boundary",
                        target.display()
                    ),
                    LinkTarget::PresentOrUnknown => continue,
                };
                findings.push(
                    Finding::new(&WLP017, Severity::Warning, relative, message).for_host(host),
                );
            }
        }
    }
}

enum LinkTarget {
    PresentOrUnknown,
    Missing,
    Escapes,
}

fn link_target(root: &Path, parent: &Path, target: &Path, boundary: Option<&Path>) -> LinkTarget {
    let (mut relative, tail) = if target.is_absolute() {
        let Ok(tail) = target.strip_prefix(root) else {
            return if boundary.is_some() {
                LinkTarget::Escapes
            } else {
                LinkTarget::PresentOrUnknown
            };
        };
        (Path::new("").to_path_buf(), tail)
    } else {
        (parent.to_path_buf(), target)
    };
    let parts: Vec<_> = tail.components().collect();
    for (index, part) in parts.iter().enumerate() {
        match part {
            Component::Normal(name) => relative.push(name),
            Component::CurDir => {},
            Component::ParentDir if relative.pop() => {},
            Component::ParentDir => {
                return if boundary.is_some() {
                    LinkTarget::Escapes
                } else {
                    LinkTarget::PresentOrUnknown
                };
            },
            _ => return LinkTarget::PresentOrUnknown,
        }
        if index + 1 == parts.len()
            && boundary.is_some_and(|boundary| !relative.starts_with(boundary))
        {
            return LinkTarget::Escapes;
        }
        match plain_metadata(root, &relative) {
            Ok(None) => return LinkTarget::Missing,
            Ok(Some(metadata)) if index + 1 < parts.len() && !metadata.is_dir() => {
                return LinkTarget::Missing;
            },
            Ok(Some(_)) => {},
            Err(_) => return LinkTarget::PresentOrUnknown,
        }
    }
    LinkTarget::PresentOrUnknown
}
