//! Hook registrations left in a reused directory build. Only metadata is read.

use super::HookOutputs;
use crate::compile::merge::Member;
use crate::output::archive::inventory::validate_component;
use crate::output::containment::{file_exists, lstat};
use crate::paths::filesystem_member_path;
use miette::{IntoDiagnostic, Result, WrapErr, bail, miette};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_core::ir::package_root;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

impl HookOutputs {
    pub(super) fn check_retained(
        &self,
        out: &Path,
        host: &HostCapabilities,
        members: &BTreeMap<PathBuf, Member>,
    ) -> Option<Diagnostic> {
        let spec = host.package?;
        let tree = Retained {
            out,
            host: host.id,
            manifest: spec.manifest_path?,
            default_hook: host
                .kinds
                .get(ArtifactKind::Hook)
                .plugin
                .layout
                .path_template,
        };
        match tree.stale(self, spec.index_path, members) {
            Ok(diag) => diag,
            Err(error) => Some(withheld(host.id, &format!("{error:#}"), None)),
        }
    }
}

struct Retained<'a> {
    out: &'a Path,
    host: &'static str,
    manifest: &'static str,
    default_hook: &'static str,
}

impl Retained<'_> {
    fn stale(
        &self,
        outputs: &HookOutputs,
        index: Option<&str>,
        members: &BTreeMap<PathBuf, Member>,
    ) -> Result<Option<Diagnostic>> {
        if !self.is_directory(Path::new(""))? {
            return Ok(None);
        }
        let packages = self.packages(outputs, index)?;
        for (package, plugin) in packages {
            if !self.is_directory(&package)? {
                if outputs.carries_hooks() && outputs.selected.contains(&plugin) {
                    self.file_exists(&package.join(self.default_hook))?;
                }
                continue;
            }
            if let Some(diag) = self.stale_package(&package, &plugin, members)? {
                return Ok(Some(diag));
            }
        }
        Ok(None)
    }

    fn packages(
        &self,
        outputs: &HookOutputs,
        index: Option<&str>,
    ) -> Result<BTreeMap<PathBuf, String>> {
        let mut packages: BTreeMap<_, _> = outputs
            .selected
            .iter()
            .map(|name| (package_root(name), name.clone()))
            .collect();
        if !outputs.complete {
            return Ok(packages);
        }
        if let Some(index) = index {
            let path = Path::new(index);
            if let Some(value) = self.read_json(path)? {
                let listed = marketplace_packages(self.host, &value)
                    .wrap_err_with(|| format!("reading {}", self.shown(path)))?;
                packages.extend(listed);
            }
        }
        let root = Path::new("plugins");
        if self.is_directory(root)? {
            let entries = std::fs::read_dir(self.absolute(root))
                .into_diagnostic()
                .wrap_err_with(|| format!("listing retained packages in {}", self.shown(root)))?;
            for entry in entries {
                let entry = entry.into_diagnostic()?;
                if entry.file_type().into_diagnostic()?.is_dir() {
                    let name = entry.file_name();
                    packages
                        .entry(root.join(&name))
                        .or_insert_with(|| name.to_string_lossy().into_owned());
                }
            }
        }
        Ok(packages)
    }

    fn stale_package(
        &self,
        package: &Path,
        plugin: &str,
        members: &BTreeMap<PathBuf, Member>,
    ) -> Result<Option<Diagnostic>> {
        let manifest = package.join(self.manifest);
        let prior = self.registrations(&manifest, self.read_json(&manifest)?.as_ref())?;
        let planned = members.get(&manifest);
        if prior.inline && planned.is_none() {
            return Ok(Some(self.stale_hook(package, &manifest, plugin, false)));
        }
        let next = planned
            .map(|member| {
                let value = parse_json(&member.contents)?;
                self.registrations(&manifest, Some(&value))
            })
            .transpose()?;
        let mut paths = prior.paths;
        if let Some(next) = &next {
            // A replacement manifest can expose an earlier unregistered default.
            paths.extend(next.paths.iter().cloned());
        }
        for hook in paths {
            let path = package.join(&hook);
            let replaced = next.as_ref().is_some_and(|next| next.paths.contains(&hook))
                && members.contains_key(&path);
            if !replaced && self.file_exists(&path)? {
                return Ok(Some(self.stale_hook(
                    package,
                    &path,
                    plugin,
                    planned.is_some(),
                )));
            }
        }
        Ok(None)
    }

    fn registrations(&self, manifest: &Path, value: Option<&Value>) -> Result<Registrations> {
        let mut result = Registrations::default();
        let hooks = value.and_then(|value| value.get("hooks"));
        if self.host == "claude-code" || hooks.is_none() {
            result.paths.insert(PathBuf::from(self.default_hook));
        }
        if let Some(hooks) = hooks {
            result
                .add(hooks, self.host == "claude-code")
                .wrap_err_with(|| {
                    format!("reading hook registration in {}", self.shown(manifest))
                })?;
        }
        Ok(result)
    }

    fn stale_hook(&self, package: &Path, hook: &Path, plugin: &str, packaged: bool) -> Diagnostic {
        let hook = self.shown(hook);
        let reason = if packaged {
            format!("`{hook}` is stale: the current package does not replace this hook")
        } else {
            let package = self.shown(package);
            format!("`{package}` is stale: the earlier hook output `{hook}` is still discoverable")
        };
        withheld(self.host, &reason, Some(plugin))
    }

    fn absolute(&self, path: &Path) -> PathBuf {
        self.out.join(self.host).join(path)
    }

    fn shown(&self, path: &Path) -> String {
        filesystem_member_path(&Path::new(self.host).join(path))
    }

    fn is_directory(&self, path: &Path) -> Result<bool> {
        let mut directory = self.out.to_path_buf();
        for component in Path::new(self.host).join(path).components() {
            directory.push(component);
            if !lstat(&directory)?.is_some_and(|kind| kind.is_dir()) {
                // Ordinary hookless builds may write through links. Those trees are outside
                // the retained, contained package inventory.
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn file_exists(&self, path: &Path) -> Result<bool> {
        file_exists(self.out, &Path::new(self.host).join(path))
    }

    fn read_json(&self, path: &Path) -> Result<Option<Value>> {
        if !self.file_exists(path)? {
            return Ok(None);
        }
        std::fs::read(self.absolute(path))
            .into_diagnostic()
            .and_then(|bytes| parse_json(&bytes))
            .map(Some)
            .wrap_err_with(|| format!("reading retained metadata {}", self.shown(path)))
    }
}

#[derive(Default)]
struct Registrations {
    paths: BTreeSet<PathBuf>,
    inline: bool,
}

impl Registrations {
    fn add(&mut self, value: &Value, claude: bool) -> Result<()> {
        let items = if let Some(items) = value.as_array().filter(|_| claude) {
            items.as_slice()
        } else {
            std::slice::from_ref(value)
        };
        for item in items {
            if let Some(path) = item.as_str() {
                let path = contained_path(path)?;
                if path.extension() != Some(OsStr::new("json")) {
                    bail!("expected a .json hook path");
                }
                self.paths.insert(path);
            } else if claude && item.is_object() {
                self.inline = true;
            } else {
                bail!("unsupported hooks field");
            }
        }
        Ok(())
    }
}

fn marketplace_packages(host: &str, index: &Value) -> Result<Vec<(PathBuf, String)>> {
    let list = index["plugins"]
        .as_array()
        .ok_or_else(|| miette!("expected a plugins array"))?;
    let mut packages = Vec::new();
    for entry in list {
        let source = &entry["source"];
        let local = if host == "codex" && source["source"] == "local" {
            &source["path"]
        } else if source.is_object() {
            continue;
        } else {
            source
        };
        let path = local
            .as_str()
            .ok_or_else(|| miette!("expected a local source path"))?;
        let package = contained_path(path)?;
        let name = entry["name"]
            .as_str()
            .ok_or_else(|| miette!("expected a plugin name"))?;
        packages.push((package, name.to_owned()));
    }
    Ok(packages)
}

fn contained_path(path: &str) -> Result<PathBuf> {
    let mut relative = PathBuf::new();
    for part in path.strip_prefix("./").unwrap_or(path).split('/') {
        if matches!(part, "." | "..") || validate_component(OsStr::new(part)).is_err() {
            bail!("expected a contained package-relative path");
        }
        relative.push(part);
    }
    Ok(relative)
}

fn parse_json(bytes: &[u8]) -> Result<Value> {
    let value: Value = serde_json::from_slice(bytes).into_diagnostic()?;
    if !value.is_object() {
        bail!("expected a JSON object");
    }
    Ok(value)
}

fn withheld(host: &str, reason: &str, plugin: Option<&str>) -> Diagnostic {
    Diagnostic::error(&rules::WLH008, format!("{host}: output withheld: {reason}"))
        .with_host(host)
        .with_plugin(plugin)
        .with_help("remove the stale or unsafe output or build into a fresh `--out`")
}
