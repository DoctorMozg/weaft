//! Resolves which role a dispatch names, across a unit and its declared local dependencies.

use super::super::condition::artifact_enabled_for;
use super::model::{RoleId, RoleIdentity};
use crate::ir::{Artifact, Collection, Plugin, Project, Unit};
use crate::params::{self, ParamValues};
use crate::pipeline::resolve::{Scope, resolve};
use std::sync::OnceLock;
use weaft_hosts::capability::HostCapabilities;

#[derive(Default)]
pub(super) struct Candidates {
    pub(super) eligible: Vec<RoleId>,
    pub(super) saw_candidate: bool,
}

pub(super) struct Catalog {
    pub(super) project: Project,
    pub(super) host: HostCapabilities,
    pub(super) beneficiary: usize,
    pub(super) params: ParamValues,
    pub(super) invocation_overrides: Vec<(String, String)>,
    pub(super) dependencies: Vec<Vec<usize>>,
    pub(super) conditions: Vec<Vec<OnceLock<Result<bool, String>>>>,
}

impl Catalog {
    pub(super) fn new(
        unit: Unit<'_>,
        host: &HostCapabilities,
        params: &ParamValues,
        invocation_overrides: &[(String, String)],
    ) -> Self {
        let project = role_project(unit.project);
        let units = project.units();
        let beneficiary = units
            .iter()
            .position(|candidate| candidate.plugin_name() == unit.plugin_name())
            .expect("beneficiary is a project unit");
        let dependencies = units
            .iter()
            .map(|&unit| direct_dependencies(unit, &units))
            .collect();
        let conditions = units
            .iter()
            .map(|unit| unit.agents().map(|_| OnceLock::new()).collect())
            .collect();
        Self {
            project,
            host: host.clone(),
            beneficiary,
            params: params.clone(),
            invocation_overrides: invocation_overrides.to_vec(),
            dependencies,
            conditions,
        }
    }

    pub(super) fn unit(&self, owner: usize) -> Unit<'_> {
        let plugin = owner.checked_sub(1).map(|index| {
            &self
                .project
                .collection
                .as_ref()
                .expect("plugin collection")
                .plugins[index]
        });
        Unit {
            project: &self.project,
            plugin,
        }
    }

    pub(super) fn selection(&self, id: RoleId) -> params::SelectionParams {
        if id.owner == self.beneficiary {
            params::SelectionParams {
                values: self.params.clone(),
                unresolved: Default::default(),
                error: None,
            }
        } else {
            params::resolve_for_selection(
                &self.unit(id.owner).info().parameters,
                &self.invocation_overrides,
            )
        }
    }

    pub(super) fn roles(&self, owner: usize) -> impl Iterator<Item = RoleId> {
        (0..self.unit(owner).artifacts().len()).map(move |index| RoleId { owner, index })
    }

    pub(super) fn artifact(&self, id: RoleId) -> &Artifact {
        &self.unit(id.owner).artifacts()[id.index]
    }

    pub(super) fn identity(&self, id: RoleId) -> RoleIdentity<'_> {
        let role = self.artifact(id);
        RoleIdentity {
            owner: self.unit(id.owner).plugin_name(),
            name: &role.frontmatter.name,
            source_path: &role.source_path,
        }
    }

    pub(super) fn eligible(&self, id: RoleId) -> Result<bool, &str> {
        let role = self.artifact(id);
        let unit = self.unit(id.owner);
        if !unit.info().targets.supports(self.host.id)
            || !role.frontmatter.targets.supports(self.host.id)
        {
            return Ok(false);
        }

        if role.frontmatter.when.is_some()
            && !*self.conditions[id.owner][id.index]
                .get_or_init(|| {
                    let local_params;
                    let values = if id.owner == self.beneficiary {
                        &self.params
                    } else {
                        local_params = params::resolve_for_selection(
                            &unit.info().parameters,
                            &self.invocation_overrides,
                        );
                        &local_params.values
                    };
                    artifact_enabled_for(role, &self.host, values)
                        .map_err(|error| error.to_string())
                })
                .as_ref()
                .map_err(String::as_str)?
        {
            return Ok(false);
        }
        Ok(resolve(role, &self.host, Scope::for_unit(unit)).writes_file())
    }

    pub(super) fn choose(&self, owner: usize, requested: &str) -> Result<RoleId, String> {
        self.unique(requested, self.candidates(owner, requested)?)
    }

    pub(super) fn candidates(&self, owner: usize, requested: &str) -> Result<Candidates, String> {
        let market = marketplace_name(&self.project);
        let (qualifier, name) =
            match requested.split_once(':') {
                Some((plugin, name)) => (
                    Some(local_name(plugin, market).ok_or_else(|| {
                        format!("role {requested:?} names a nonlocal marketplace")
                    })?),
                    name,
                ),
                None => (None, requested),
            };
        let matches = |candidate| {
            self.roles(candidate)
                .filter(|id| self.identity(*id).name == name)
        };
        let mut candidates = Candidates::default();
        let collect = |candidate, found: &mut Candidates| -> Result<(), String> {
            for id in matches(candidate) {
                found.saw_candidate = true;
                if self.eligible(id).map_err(str::to_owned)? {
                    found.eligible.push(id);
                }
            }
            Ok(())
        };

        if qualifier.is_none() || qualifier == self.unit(owner).plugin_name() {
            collect(owner, &mut candidates)?;
            if !candidates.eligible.is_empty() {
                return Ok(candidates);
            }
        }
        for &dependency in &self.dependencies[owner] {
            if qualifier.is_none() || qualifier == self.unit(dependency).plugin_name() {
                collect(dependency, &mut candidates)?;
            }
        }
        Ok(candidates)
    }

    pub(super) fn unique(
        &self,
        requested: &str,
        Candidates {
            eligible,
            saw_candidate,
        }: Candidates,
    ) -> Result<RoleId, String> {
        let mut eligible = eligible.into_iter();
        match (eligible.next(), eligible.next()) {
            (Some(role), None) => Ok(role),
            (Some(first), Some(second)) => Err(format!(
                "ambiguous role {requested:?}: {}",
                std::iter::once(first)
                    .chain(std::iter::once(second))
                    .chain(eligible)
                    .map(|id| self.qualified(id))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
            _ if !saw_candidate => Err(format!(
                "unknown role {requested:?} in this unit or its declared local dependencies"
            )),
            _ => Err(format!(
                "role {requested:?} is excluded for {}",
                self.host.id
            )),
        }
    }

    pub(super) fn qualified(&self, id: RoleId) -> String {
        let role = self.identity(id);
        role.owner.map_or_else(
            || role.name.to_owned(),
            |owner| format!("{owner}:{}", role.name),
        )
    }
}

/// Whether a direct local dependency can supply a reference role before any render.
#[must_use]
pub fn has_direct_reference_dependency(unit: Unit<'_>, host: &HostCapabilities) -> bool {
    let units = unit.project.units();
    direct_dependencies(unit, &units).into_iter().any(|index| {
        let dependency = units[index];
        dependency.info().targets.supports(host.id)
            && dependency.agents().any(|role| {
                role.frontmatter.targets.supports(host.id)
                    && resolve(role, host, Scope::for_unit(dependency)).is_reference_file()
            })
    })
}

pub(super) fn direct_dependencies(unit: Unit<'_>, units: &[Unit<'_>]) -> Vec<usize> {
    let market = marketplace_name(unit.project);
    let mut owners = Vec::new();
    for declared in unit
        .plugin
        .into_iter()
        .flat_map(|p| &p.manifest.dependencies)
    {
        let Some(name) = local_name(declared, market) else {
            continue;
        };
        if let Some(owner) = units.iter().position(|u| u.plugin_name() == Some(name)) {
            if !owners.contains(&owner) {
                owners.push(owner);
            }
        }
    }
    owners
}

pub(super) fn role_project(project: &Project) -> Project {
    // MiniJinja owns its callbacks, so snapshot only the artifacts they can dispatch.
    let agents = |plugin| Unit { project, plugin }.agents().cloned().collect();
    let collection = project.collection.as_ref().map(|collection| Collection {
        plugins_dir: collection.plugins_dir.clone(),
        marketplace: collection.marketplace.clone(),
        shared_resources: Vec::new(),
        plugins: collection
            .plugins
            .iter()
            .map(|plugin| Plugin {
                name: plugin.name.clone(),
                dir: plugin.dir.clone(),
                manifest: plugin.manifest.clone(),
                info: plugin.info.clone(),
                artifacts: agents(Some(plugin)),
                shadowed_skills: Vec::new(),
                root_files: Default::default(),
            })
            .collect(),
    });
    Project {
        root: project.root.clone(),
        info: project.info.clone(),
        artifacts: agents(None),
        collection,
        warnings: Vec::new(),
    }
}

pub(super) fn marketplace_name(project: &Project) -> Option<&str> {
    project
        .collection
        .as_ref()?
        .marketplace
        .as_ref()
        .map(|m| m.name.as_str())
}

pub(super) fn local_name<'a>(declared: &'a str, market: Option<&str>) -> Option<&'a str> {
    match declared.split_once('@') {
        Some((owner, named_market)) => (market == Some(named_market)).then_some(owner),
        None => Some(declared),
    }
}
