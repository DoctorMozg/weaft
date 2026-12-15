//! Per-target inventory and checked functions behind the opt-in template library.
use crate::compile::RenderCtx;
use crate::ir::{Artifact, Project};
use crate::pipeline::emit::output_path;
use crate::pipeline::resolve::{Scope, resolve};
use crate::{Diagnostic, WeftError, fs, lint};
use minijinja::{Environment, Error, ErrorKind, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::{operations, rules};

type Entries = BTreeMap<String, BTreeMap<String, Vec<String>>>;

#[derive(Default)]
struct Package {
    entries: Entries,
    assets: BTreeMap<String, PathBuf>,
    dependencies: Vec<String>,
    profiles: BTreeMap<String, Result<crate::profiles::Profile, String>>,
}

#[derive(Default)]
struct Graph {
    edges: BTreeMap<String, BTreeSet<String>>,
    warnings: Vec<Diagnostic>,
    roles: BTreeSet<(String, String, String)>,
}

impl Graph {
    fn connect(&mut self, from: &str, to: &str) -> Result<(), Error> {
        let mut stack = vec![to];
        let mut seen = BTreeSet::new();
        while let Some(node) = stack.pop() {
            if node == from {
                return Err(invalid(format!(
                    "cyclic operation reference: {from} -> {to}"
                )));
            }
            if seen.insert(node) {
                if let Some(next) = self.edges.get(node) {
                    stack.extend(next.iter().map(String::as_str));
                }
            }
        }
        self.edges.entry(from.into()).or_default().insert(to.into());
        Ok(())
    }
}

/// The resolved output for one target. Queries do not create dependency edges.
#[derive(Clone)]
pub struct Inventory {
    host: &'static str,
    packages: Arc<BTreeMap<String, Package>>,
    graph: Arc<Mutex<Graph>>,
    beneficiary: Option<String>,
}

impl Inventory {
    pub fn new(project: &Project, host: &HostCapabilities) -> Result<Self, WeftError> {
        let mut packages = BTreeMap::new();
        for unit in project.units() {
            if unit.plugin.is_some() && !lint::unit_hosts(unit).iter().any(|h| h.id == host.id) {
                continue;
            }
            let mut package = Package::default();
            if let Some(plugin) = unit.plugin {
                package
                    .dependencies
                    .clone_from(&plugin.manifest.dependencies);
            }
            for artifact in unit.artifacts() {
                if !artifact.frontmatter.targets.supports(host.id) {
                    continue;
                }
                let resolved = resolve(artifact, host, Scope::for_unit(unit));
                if !resolved.writes_file() {
                    continue;
                }
                let kind = artifact.kind.serde_name();
                let name = &artifact.frontmatter.name;
                let path = output_path(&resolved, name)
                    .to_string_lossy()
                    .replace('\\', "/");
                if artifact.kind == ArtifactKind::Subagent {
                    package.profiles.insert(
                        name.clone(),
                        crate::profiles::for_reference(artifact, unit.info(), host),
                    );
                }
                let entries = package.entries.entry(kind.into()).or_default();
                entries.entry(name.clone()).or_default().push(path);
                if artifact.kind == ArtifactKind::McpServer {
                    for server in unit.info().mcp_servers.keys() {
                        package
                            .entries
                            .entry("mcp".into())
                            .or_default()
                            .insert(server.clone(), vec![server.clone()]);
                    }
                }
            }
            if unit.skills().next().is_some() {
                for asset in fs::list_assets(unit.source_dir())? {
                    package.assets.insert(
                        asset.relative.to_string_lossy().replace('\\', "/"),
                        asset.absolute,
                    );
                }
            }
            packages.insert(unit.plugin_name().unwrap_or_default().to_owned(), package);
        }
        Ok(Self {
            host: host.id,
            packages: Arc::new(packages),
            graph: Arc::default(),
            beneficiary: None,
        })
    }

    /// Render reached dependencies in their own source context for the selected package.
    #[must_use]
    pub fn for_beneficiary(&self, beneficiary: &str) -> Self {
        Self {
            beneficiary: Some(beneficiary.to_owned()),
            ..self.clone()
        }
    }

    /// Drain reached role requests in stable beneficiary, source, role order.
    pub fn take_roles(&self) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.graph.lock().expect("operation graph poisoned").roles)
            .into_iter()
            .collect()
    }

    pub fn take_warnings(&self) -> Vec<Diagnostic> {
        std::mem::take(
            &mut self
                .graph
                .lock()
                .expect("operation graph poisoned")
                .warnings,
        )
    }

    fn lookup(
        &self,
        owner: &str,
        kind: &str,
        name: &str,
    ) -> Result<Option<(String, String)>, Error> {
        let package = self
            .packages
            .get(owner)
            .ok_or_else(|| invalid(format!("unknown package {owner}")))?;
        let paths = |pkg: &Package| {
            pkg.entries
                .get(kind)
                .and_then(|names| names.get(name))
                .cloned()
                .unwrap_or_default()
        };
        let mut matches: Vec<_> = paths(package)
            .into_iter()
            .map(|p| (owner.to_owned(), p))
            .collect();
        if matches.is_empty() && kind == "subagent" {
            for dep in &package.dependencies {
                if let Some(other) = self.packages.get(dep) {
                    matches.extend(paths(other).into_iter().map(|p| (dep.clone(), p)));
                }
            }
        }
        if matches.len() > 1 {
            return Err(invalid(format!(
                "ambiguous {kind} {name} for {}",
                self.host
            )));
        }
        Ok(matches.pop())
    }
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidOperation, message.into())
}

fn check_name(kind: &str, name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.contains(['\\', ':'])
        || name.split('/').any(|s| matches!(s, "" | "." | ".."))
        || (kind != "asset" && name.contains('/'))
    {
        return Err(invalid(format!("invalid {kind} reference {name:?}")));
    }
    Ok(())
}

struct Site {
    host: HostCapabilities,
    owner: Option<String>,
    name: String,
    kind: ArtifactKind,
    inventory: Option<Inventory>,
}

impl Site {
    fn inventory(&self) -> Result<&Inventory, Error> {
        self.inventory
            .as_ref()
            .filter(|i| i.host == self.host.id)
            .ok_or_else(|| invalid(format!("missing operation inventory for {}", self.host.id)))
    }

    fn owner(&self) -> &str {
        self.owner.as_deref().unwrap_or_default()
    }

    fn supports(&self, name: &str) -> Result<bool, Error> {
        operations::support(&self.host, name, self.kind == ArtifactKind::Subagent)
            .map(operations::Support::verified)
            .ok_or_else(|| invalid(format!("unknown operation {name:?} for {}", self.host.id)))
    }

    fn tool(&self, name: &str) -> Result<Option<&'static str>, Error> {
        let verified = self.supports(name)?;
        Ok(operations::tool_name(&self.host, name).filter(|_| verified))
    }

    fn warn(&self, message: String) -> Result<String, Error> {
        let inv = self.inventory()?;
        let plugin = inv.beneficiary.as_deref().or(self.owner.as_deref());
        let message = if plugin == self.owner.as_deref() {
            message
        } else {
            format!("{} (source plugin {})", message, self.owner())
        };
        inv.graph
            .lock()
            .expect("operation graph poisoned")
            .warnings
            .push(
                Diagnostic::warning(&rules::WLT004, message)
                    .with_host(self.host.id)
                    .with_artifact(self.kind, &self.name)
                    .with_plugin(plugin),
            );
        Ok(String::new())
    }

    fn profile(&self, role: Option<&str>) -> Result<Value, Error> {
        let inv = self.inventory()?;
        let key = role
            .or_else(|| (self.kind == ArtifactKind::Subagent).then_some(self.name.as_str()))
            .ok_or_else(|| invalid("expected a subagent name"))?;
        let (owner, _) = inv
            .lookup(self.owner(), "subagent", key)?
            .ok_or_else(|| invalid(format!("unknown role {key}")))?;
        let profile = inv.packages[&owner].profiles[key]
            .as_ref()
            .map_err(|e| invalid(e.clone()))?;
        Ok(Value::from_serialize(profile))
    }

    fn location(&self, name: &str, scope: &str) -> Result<String, Error> {
        if scope == "plugin" {
            let plugin = self
                .owner
                .as_deref()
                .ok_or_else(|| invalid(format!("{name} requires a plugin")))?;
            let mut path = crate::plugin::package_root(plugin);
            if name == "plugin_manifest" {
                path.push(
                    self.host
                        .package
                        .and_then(|p| p.manifest_path)
                        .ok_or_else(|| invalid(format!("no manifest for {}", self.host.id)))?,
                );
            }
            return Ok(path.to_string_lossy().replace('\\', "/"));
        }
        operations::location(self.host.id, name, scope)
            .map(str::to_owned)
            .ok_or_else(|| {
                invalid(format!(
                    "{}: unknown {scope} location for {name}",
                    self.host.id
                ))
            })
    }

    fn asset(&self, key: &str, mode: &str) -> Result<Option<String>, Error> {
        let inv = self.inventory()?;
        let owner = self.owner();
        let file = inv.packages.get(owner).and_then(|p| p.assets.get(key));
        if mode == "embed" {
            let file = file.ok_or_else(|| invalid(format!("missing asset {key}")))?;
            return std::fs::read_to_string(file)
                .map(Some)
                .map_err(|e| invalid(format!("cannot embed {key}: {e}")));
        }
        if !self.host.supports_assets || self.kind != ArtifactKind::Skill || file.is_none() {
            return Ok(None);
        }
        Ok(inv.lookup(owner, "skill", &self.name)?.and_then(|(_, p)| {
            Path::new(&p)
                .parent()
                .map(|d| d.join(key).to_string_lossy().replace('\\', "/"))
        }))
    }

    fn lookup(&self, reference: &str, key: &str, mode: &str) -> Result<Value, Error> {
        check_name(reference, key)?;
        let owner = self.owner();
        let mut destination = owner.to_owned();
        let path = match reference {
            "tool" => self.tool(key)?.map(str::to_owned),
            "asset" => self.asset(key, mode)?,
            "skill" | "subagent" | "command" | "mcp" => self
                .inventory()?
                .lookup(owner, reference, key)?
                .map(|(resolved, path)| {
                    destination = resolved;
                    path
                }),
            _ => return Err(invalid(format!("unknown reference kind {reference}"))),
        };
        if mode == "query" {
            return Ok(path.is_some().into());
        }
        let path = path
            .ok_or_else(|| invalid(format!("{}: unavailable {reference} {key:?}", self.host.id)))?;
        if mode == "dir" {
            return Ok(path
                .rsplit_once('/')
                .map_or(".", |(dir, _)| dir)
                .to_owned()
                .into());
        }
        if mode == "invoke" {
            let source = format!("{owner}/{}/{}", self.kind.serde_name(), self.name);
            let inv = self.inventory()?;
            let mut graph = inv.graph.lock().expect("operation graph poisoned");
            graph.connect(&source, &format!("{destination}/{reference}/{key}"))?;
            if inv.host == "codex" && !owner.is_empty() && reference == "subagent" {
                // Codex also emits native project agents outside the plugin package.
                if self.kind == ArtifactKind::Subagent && inv.beneficiary.is_none() {
                    return Ok(path.into());
                }
                let beneficiary = inv.beneficiary.as_deref().unwrap_or(owner);
                graph
                    .roles
                    .insert((beneficiary.to_owned(), destination, key.to_owned()));
                return Ok(format!("roles/{key}.md").into());
            }
        }
        Ok(path.into())
    }
}

pub(crate) fn register(
    env: &mut Environment<'static>,
    ctx: &RenderCtx<'_>,
    artifact: &Artifact,
    inventory: Option<&Inventory>,
) {
    let id = ctx.host.id;
    let site = Arc::new(Site {
        host: ctx.host.clone(),
        owner: ctx.plugin.map(|p| p.name.to_owned()),
        name: artifact.frontmatter.name.clone(),
        kind: artifact.kind,
        inventory: inventory.cloned(),
    });
    let s = site.clone();
    env.add_function("_ops_supports", move |op: &str| s.supports(op));
    env.add_function("_ops_error", move |message: String| -> Result<(), Error> {
        Err(invalid(format!("{id}: {message}")))
    });
    let s = site.clone();
    env.add_function("_ops_warn", move |message: String| s.warn(message));
    let s = site.clone();
    env.add_function("_ops_tool", move |name: &str| {
        s.tool(name)?
            .ok_or_else(|| invalid(format!("{id}: unavailable tool {name:?}")))
    });
    let s = site.clone();
    env.add_function("_ops_profile", move |role: Option<&str>| s.profile(role));
    let s = site.clone();
    env.add_function("_ops_location", move |name: &str, scope: &str| {
        s.location(name, scope)
    });
    let s = site.clone();
    env.add_function("_ops_available", move |kind: &str, key: &str| {
        s.lookup(kind, key, "query")
    });
    env.add_function("_ops_lookup", move |kind: &str, key: &str, mode: &str| {
        site.lookup(kind, key, mode)
    });
}
