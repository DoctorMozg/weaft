//! Per-target inventory and checked functions behind the opt-in template library.
use crate::compile::RenderCtx;
use crate::diag::{Diagnostic, WeftError};
use crate::dispatch::DispatchRun;
use crate::ir::Project;
use crate::ir::{ModelProfiles, ModelTier};
use crate::pipeline::emit::output_path;
use crate::pipeline::resolve::{Scope, resolve};
use crate::read_companion::CompanionReader;
use crate::{fs, lint};
use minijinja::value::Kwargs;
use minijinja::{Environment, Error, ErrorKind, State, Value};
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
}

#[derive(Default)]
struct Graph {
    edges: BTreeMap<String, BTreeSet<String>>,
    warnings: Vec<Diagnostic>,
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
}

impl Inventory {
    pub fn new(project: &Project, host: &HostCapabilities) -> Result<Self, WeftError> {
        let mut packages = BTreeMap::new();
        for unit in project.units() {
            if unit.plugin.is_some() && !lint::unit_hosts(unit).iter().any(|h| h.id == host.id) {
                continue;
            }
            let mut package = Package::default();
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
        })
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
        if matches.len() > 1 {
            return Err(invalid(format!(
                "ambiguous {kind} {name} for {}",
                self.host
            )));
        }
        Ok(matches.pop())
    }
}

#[derive(Debug, thiserror::Error)]
#[error("portable operation failed")]
pub(crate) struct OperationFailure;

pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidOperation, message.into()).with_source(OperationFailure)
}

pub(crate) fn check_name(kind: &str, name: &str) -> Result<(), Error> {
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
    dispatch: Option<DispatchRun>,
    model_profiles: ModelProfiles,
    companions: Option<Arc<CompanionReader>>,
}

/// The body being rendered: its kind and name, and its companions if it is a directory skill's.
pub(crate) type Caller<'a> = ((ArtifactKind, &'a str), Option<Arc<CompanionReader>>);

impl Site {
    fn new(
        ctx: &RenderCtx<'_>,
        ((kind, name), companions): Caller<'_>,
        dispatch: Option<&DispatchRun>,
    ) -> Self {
        Self {
            host: ctx.host.clone(),
            owner: ctx.plugin.map(|p| p.name.to_owned()),
            name: name.to_owned(),
            kind,
            dispatch: dispatch.cloned(),
            model_profiles: ctx.project.model_profiles.clone(),
            companions,
        }
    }

    fn inventory(&self) -> Result<&Inventory, Error> {
        self.dispatch
            .as_ref()
            .map(|run| &run.inventory)
            .filter(|i| i.host == self.host.id)
            .ok_or_else(|| invalid(format!("missing operation inventory for {}", self.host.id)))
    }

    fn owner(&self) -> &str {
        self.owner.as_deref().unwrap_or_default()
    }

    fn supports(&self, name: &str) -> Result<bool, Error> {
        if name == "read_companion" {
            // The host profile describes a directory skill; the answer depends on the caller.
            return Ok(self.companions.as_ref().is_some_and(|c| c.ships()));
        }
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
        let plugin = self
            .dispatch
            .as_ref()
            .and_then(DispatchRun::beneficiary)
            .or(self.owner.as_deref());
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
                Diagnostic::warning(&rules::WLT006, message)
                    .with_host(self.host.id)
                    .with_artifact(self.kind, &self.name)
                    .with_plugin(plugin),
            );
        Ok(String::new())
    }

    fn profile(&self, role: Option<&str>) -> Result<Value, Error> {
        let key = role
            .or_else(|| (self.kind == ArtifactKind::Subagent).then_some(self.name.as_str()))
            .ok_or_else(|| invalid("expected a subagent name"))?;
        self.dispatch
            .as_ref()
            .ok_or_else(|| invalid("missing operation inventory"))?
            .profile(key)
            .map_err(invalid)
    }

    fn tier_model(&self, tier: &str) -> Result<String, Error> {
        let key: ModelTier = yaml_serde::from_value(tier.into())
            .map_err(|_| invalid(format!("unknown model tier {tier:?}")))?;
        if key == ModelTier::Inherit {
            return Ok("inherit".into());
        }
        self.model_profiles
            .get(&key)
            .and_then(|hosts| hosts.get(self.host.id))
            .and_then(|profile| profile.model.as_ref())
            .filter(|model| {
                !model.is_empty() && *model != "inherit" && !model.chars().any(char::is_whitespace)
            })
            .cloned()
            .ok_or_else(|| {
                invalid(format!(
                    "{}: no model mapping for tier {tier:?}",
                    self.host.id
                ))
            })
    }

    fn location(&self, name: &str, scope: &str) -> Result<String, Error> {
        if name == "skill_dir" && scope == "runtime" && self.kind != ArtifactKind::Skill {
            return Err(invalid("skill_dir requires a skill"));
        }
        if name == "plugin_root" && scope == "runtime" && self.owner.is_none() {
            return Err(invalid("plugin_root requires a plugin"));
        }
        if name == "plugin_manifest" && scope == "relative" {
            if self.owner.is_none() {
                return Err(invalid("plugin_manifest requires a plugin"));
            }
            return self
                .host
                .package
                .and_then(|p| p.manifest_path)
                .map(str::to_owned)
                .ok_or_else(|| invalid(format!("no manifest for {}", self.host.id)));
        }
        if scope == "plugin" && matches!(name, "plugin_root" | "plugin_manifest") {
            let plugin = self
                .owner
                .as_deref()
                .ok_or_else(|| invalid(format!("{name} requires a plugin")))?;
            let mut path = crate::ir::package_root(plugin);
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
        if reference == "subagent" {
            let run = self
                .dispatch
                .as_ref()
                .ok_or_else(|| invalid("missing role lookup context"))?;
            let path = run.role_path(key).map_err(invalid)?;
            return if mode == "query" {
                Ok(path.is_some().into())
            } else {
                path.map(Value::from)
                    .ok_or_else(|| invalid(format!("unavailable role {key}")))
            };
        }
        check_name(reference, key)?;
        let owner = self.owner();
        let mut destination = owner.to_owned();
        let path = match reference {
            "tool" => self.tool(key)?.map(str::to_owned),
            "asset" => self.asset(key, mode)?,
            "skill" | "command" | "mcp" => {
                self.inventory()?
                    .lookup(owner, reference, key)?
                    .map(|(resolved, path)| {
                        destination = resolved;
                        path
                    })
            },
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
        }
        Ok(path.into())
    }
}

fn register_companion(env: &mut Environment<'static>, site: &Arc<Site>) {
    let s = site.clone();
    env.add_function("_ops_companion", move |state: &State<'_, '_>, path: &str| {
        s.companions
            .as_ref()
            .ok_or_else(|| {
                invalid(format!(
                    "{}: read_companion works only in a directory skill, its companions and the fragments they use",
                    s.host.id
                ))
            })?
            .read(state, path)
    });
}

pub(crate) fn register(
    env: &mut Environment<'static>,
    ctx: &RenderCtx<'_>,
    caller: Caller<'_>,
    dispatch: Option<&DispatchRun>,
) {
    let id = ctx.host.id;
    let site = Arc::new(Site::new(ctx, caller, dispatch));
    register_companion(env, &site);
    let s = site.clone();
    env.add_function("_ops_supports", move |op: &str| s.supports(op));
    env.add_function("_ops_error", move |message: String| -> Result<(), Error> {
        Err(invalid(format!("{id}: {message}")))
    });
    let s = site.clone();
    env.add_function("_ops_warn", move |message: String| s.warn(message));
    let s = site.clone();
    env.add_function("_ops_tool", move |name: &str, kwargs: Kwargs| {
        let fallback: Option<String> = kwargs.get("fallback")?;
        kwargs.assert_all_used()?;
        s.tool(name)?
            .map(str::to_owned)
            .or(fallback)
            .ok_or_else(|| invalid(format!("{id}: unavailable tool {name:?}")))
    });
    let s = site.clone();
    env.add_function("_ops_tool_label", move |name: &str, kwargs: Kwargs| {
        let fallback: Option<String> = kwargs.get("fallback")?;
        kwargs.assert_all_used()?;
        s.supports(name)?;
        let label = match (s.host.id, name) {
            ("antigravity", "ask_user") => Some("ask_question"),
            ("antigravity", "tool_search") => Some("tool_search"),
            _ => operations::tool_name(&s.host, name),
        };
        label
            .map(str::to_owned)
            .or(fallback)
            .ok_or_else(|| invalid(format!("{id}: no tool label for {name:?}")))
    });
    let s = site.clone();
    env.add_function("_ops_profile", move |role: Option<&str>| s.profile(role));
    let s = site.clone();
    env.add_function("_ops_tier_model", move |tier: &str| s.tier_model(tier));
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
