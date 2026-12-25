//! The checked functions one rendered body calls through the template library.

use super::super::context::RenderCtx;
use super::super::dispatch::DispatchRun;
use super::super::error::{check_name, invalid};
use super::super::inventory::Inventory;
use super::super::read_companion::CompanionReader;
use crate::diag::Diagnostic;
use crate::ir::{ModelProfiles, ModelTier};
use minijinja::{Error, Value};
use std::path::Path;
use std::sync::Arc;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::{operations, rules};

pub(super) struct Site {
    pub(super) host: HostCapabilities,
    owner: Option<String>,
    name: String,
    kind: ArtifactKind,
    dispatch: Option<DispatchRun>,
    model_profiles: ModelProfiles,
    pub(super) companions: Option<Arc<CompanionReader>>,
}

/// The body being rendered: its kind and name, and its companions if it is a directory skill's.
pub(crate) struct Caller<'a> {
    pub kind: ArtifactKind,
    pub name: &'a str,
    pub companions: Option<Arc<CompanionReader>>,
}

impl Site {
    pub(super) fn new(
        ctx: &RenderCtx<'_>,
        Caller {
            kind,
            name,
            companions,
        }: Caller<'_>,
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

    pub(super) fn supports(&self, name: &str) -> Result<bool, Error> {
        if name == "read_companion" {
            // The host profile describes a directory skill; the answer depends on the caller.
            return Ok(self.companions.as_ref().is_some_and(|c| c.ships()));
        }
        operations::support(&self.host, name, self.kind == ArtifactKind::Subagent)
            .map(operations::Support::verified)
            .ok_or_else(|| invalid(format!("unknown operation {name:?} for {}", self.host.id)))
    }

    pub(super) fn tool(&self, name: &str) -> Result<Option<&'static str>, Error> {
        let verified = self.supports(name)?;
        Ok(operations::tool_name(&self.host, name).filter(|_| verified))
    }

    pub(super) fn warn(&self, message: String) -> Result<String, Error> {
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

    pub(super) fn profile(&self, role: Option<&str>) -> Result<Value, Error> {
        let key = role
            .or_else(|| (self.kind == ArtifactKind::Subagent).then_some(self.name.as_str()))
            .ok_or_else(|| invalid("expected a subagent name"))?;
        self.dispatch
            .as_ref()
            .ok_or_else(|| invalid("missing operation inventory"))?
            .profile(key)
            .map_err(invalid)
    }

    pub(super) fn tier_model(&self, tier: &str) -> Result<String, Error> {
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

    pub(super) fn location(&self, name: &str, scope: &str) -> Result<String, Error> {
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

    pub(super) fn lookup(&self, reference: &str, key: &str, mode: &str) -> Result<Value, Error> {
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
