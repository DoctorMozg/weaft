//! Codex role resolution and the rendered dispatch graph for one beneficiary.

use crate::companions::SourceDiscovery;
use crate::compile::{self, RenderCtx};
use crate::diag::{Diagnostic, WeftError};
use crate::ir::{Artifact, Project, Unit};
use crate::operations::Inventory;
use crate::overrides::{self, AuthoredLeaf, OverrideView};
use crate::params::{self, ParamValues};
use crate::pipeline::map::{NoTransforms, map_fields, mapped_value_findings};
use crate::pipeline::resolve::{Resolved, Scope, resolve};
use crate::plugin::{Collection, Plugin};
use minijinja::{Error, ErrorKind, Value, context};
use std::error::Error as _;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleIdentity<'a> {
    pub owner: Option<&'a str>,
    pub name: &'a str,
    pub source_path: &'a Path,
}

#[derive(Debug, Clone)]
pub struct RolePin {
    pub value: String,
    pub authored: Option<AuthoredLeaf>,
}

#[derive(Debug, Clone)]
pub struct RolePins {
    pub flagship: bool,
    pub model: Option<RolePin>,
    pub effort: Option<RolePin>,
}

#[derive(Debug, Clone)]
pub struct ReachedRole<'a> {
    pub identity: RoleIdentity<'a>,
    pub beneficiary: Option<&'a str>,
    pub body: String,
    pub pins: RolePins,
}

/// A dispatch callback reached by the latest render, even if lookup or rendering fails.
#[derive(Debug, Clone)]
pub struct DispatchRequest {
    pub role: String,
    pub caller: String,
    pub source: String,
    pub host: &'static str,
    pub beneficiary: Option<String>,
}

/// A mapped-value finding with the beneficiary kept separate from the diagnostic's source.
#[derive(Debug)]
pub struct RoleFinding<'a> {
    pub diagnostic: Diagnostic,
    pub beneficiary: Option<&'a str>,
}

/// A reached dependency's rejected parameter, owned by its index in `Project::units()`.
#[derive(Debug, thiserror::Error)]
#[error("{diagnostic}")]
pub struct DependencyParameterError {
    pub owner: usize,
    pub plugin: String,
    pub host: &'static str,
    diagnostic: WeftError,
}

impl DependencyParameterError {
    #[must_use]
    pub fn from_render(error: &WeftError) -> Option<&Self> {
        let mut cause = error.source();
        while let Some(inner) = cause {
            if let Some(error) = inner.downcast_ref::<Self>() {
                return Some(error);
            }
            cause = inner.source();
        }
        None
    }

    #[must_use]
    pub fn diagnostic(&self) -> WeftError {
        let WeftError::ParamType {
            name,
            expected,
            got,
        } = &self.diagnostic
        else {
            unreachable!("dependency parameter errors contain only type mismatches");
        };
        WeftError::ParamType {
            name: name.clone(),
            expected,
            got: got.clone(),
        }
    }
}

/// A host and beneficiary's lookup, reused across their rendered entry points.
pub struct RoleLookup<'a> {
    unit: Unit<'a>,
    host: &'a HostCapabilities,
    params: &'a ParamValues,
    invocation_overrides: &'a [(String, String)],
    token_accounting: bool,
    catalog: OnceLock<Arc<Catalog>>,
    inventory: OnceLock<Inventory>,
    results: Arc<Mutex<DispatchResults>>,
}

impl<'a> RoleLookup<'a> {
    /// Pass the beneficiary's resolved parameters and the invocation's original key/value pairs.
    /// Dependencies resolve those pairs against their own declarations only when dispatched.
    #[must_use]
    pub fn new(
        unit: Unit<'a>,
        host: &'a HostCapabilities,
        params: &'a ParamValues,
        invocation_overrides: &'a [(String, String)],
    ) -> Self {
        Self {
            unit,
            host,
            params,
            invocation_overrides,
            token_accounting: false,
            catalog: OnceLock::new(),
            inventory: OnceLock::new(),
            results: Arc::default(),
        }
    }

    /// Validate each token accounting site and preserve its dependency parameter errors.
    #[must_use]
    pub fn for_tokens(
        unit: Unit<'a>,
        host: &'a HostCapabilities,
        params: &'a ParamValues,
        invocation_overrides: &'a [(String, String)],
    ) -> Self {
        Self {
            token_accounting: true,
            ..Self::new(unit, host, params, invocation_overrides)
        }
    }

    /// Evaluate a site without committing its dispatches to this lookup.
    #[must_use]
    pub fn isolated(&self) -> Self {
        Self {
            token_accounting: self.token_accounting,
            ..Self::new(self.unit, self.host, self.params, self.invocation_overrides)
        }
    }

    /// Conservative inventory through eligible local dependency edges. This never resolves pins.
    #[must_use]
    pub fn claims(&self) -> Vec<RoleIdentity<'_>> {
        let catalog = self.catalog();
        let mut owners = vec![catalog.beneficiary];
        let mut claims = Vec::new();
        let mut index = 0;
        while let Some(&owner) = owners.get(index) {
            claims.extend(
                catalog
                    .roles(owner)
                    .filter(|id| catalog.eligible(*id).is_ok_and(|enabled| enabled))
                    .map(|id| catalog.identity(id)),
            );
            for &dependency in &catalog.dependencies[owner] {
                if catalog
                    .unit(dependency)
                    .info()
                    .targets
                    .supports(catalog.host.id)
                    && !owners.contains(&dependency)
                {
                    owners.push(dependency);
                }
            }
            index += 1;
        }
        claims
    }

    /// Successfully rendered reference roles in the order first reached.
    #[must_use]
    pub fn reached(&self) -> Vec<ReachedRole<'_>> {
        let catalog = self.catalog();
        let results = self.results.lock().expect("role lookup poisoned");
        results
            .reached
            .iter()
            .map(|(id, output)| ReachedRole {
                identity: catalog.identity(*id),
                beneficiary: catalog.unit(catalog.beneficiary).plugin_name(),
                body: output.body.clone(),
                pins: output.pins.clone(),
            })
            .collect()
    }

    /// Requests from the latest render, including nested callers and failed lookups.
    #[must_use]
    pub fn last_requests(&self) -> Vec<DispatchRequest> {
        self.results
            .lock()
            .expect("role lookup poisoned")
            .last_requests
            .clone()
    }

    /// Resolved reference roles attempted by a render, including bodies that failed to render.
    #[must_use]
    pub fn attempted(&self) -> Vec<RoleIdentity<'_>> {
        let results = self.results.lock().expect("role lookup poisoned");
        if results.attempted.is_empty() {
            return Vec::new();
        }
        results
            .attempted
            .iter()
            .map(|id| self.catalog().identity(*id))
            .collect()
    }

    /// Findings retained at pin evaluation, including from renders that fail afterward.
    #[must_use]
    pub fn findings(&self) -> Vec<RoleFinding<'_>> {
        self.results
            .lock()
            .expect("role lookup poisoned")
            .findings
            .iter()
            .flat_map(|(_, findings)| findings.iter().cloned())
            .map(|diagnostic| RoleFinding {
                diagnostic,
                beneficiary: self.unit.plugin_name(),
            })
            .collect()
    }

    fn catalog(&self) -> &Arc<Catalog> {
        self.catalog.get_or_init(|| {
            Arc::new(Catalog::new(
                self.unit,
                self.host,
                self.params,
                self.invocation_overrides,
            ))
        })
    }

    pub fn take_warnings(&self) -> Vec<Diagnostic> {
        self.inventory
            .get()
            .map_or_else(Vec::new, Inventory::take_warnings)
    }

    pub(crate) fn render<T>(
        &self,
        ctx: &RenderCtx<'_>,
        render: impl FnOnce(Option<&DispatchRun>) -> Result<T, WeftError>,
    ) -> Result<T, WeftError> {
        if ctx.host.id != self.host.id
            || ctx.project_root != self.unit.project.root
            || ctx.source_dir != self.unit.source_dir()
            || ctx.params != self.params
            || ctx.host.kinds.get(ArtifactKind::Subagent).plugin
                != self.host.kinds.get(ArtifactKind::Subagent).plugin
        {
            self.results
                .lock()
                .expect("role lookup poisoned")
                .last_requests
                .clear();
            return render(None);
        }
        let catalog = self.catalog().clone();
        if self.inventory.get().is_none() {
            let inventory = Inventory::new(self.unit.project, self.host)?;
            self.inventory.get_or_init(|| inventory);
        }
        let run = DispatchRun {
            inventory: self.inventory.get().expect("initialized inventory").clone(),
            catalog,
            sources: ctx.sources().clone(),
            token_accounting: self.token_accounting,
            stack: Vec::new(),
            requests: Arc::default(),
            pending: Arc::default(),
            results: Arc::clone(&self.results),
        };
        let output = render(Some(&run));
        let mut requests = run.requests.lock().expect("dispatch graph poisoned");
        let mut results = self.results.lock().expect("role lookup poisoned");
        results.last_requests = std::mem::take(&mut requests);
        let output = output?;
        let mut pending = run.pending.lock().expect("dispatch graph poisoned");
        for (id, output) in pending.drain(..) {
            if !results.reached.iter().any(|(known, _)| *known == id) {
                results
                    .reached
                    .push((id, output.expect("completed dispatch role")));
            }
        }
        Ok(output)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RoleId {
    owner: usize,
    index: usize,
}

#[derive(Default)]
struct Candidates {
    eligible: Vec<RoleId>,
    saw_candidate: bool,
}

struct Catalog {
    project: Project,
    host: HostCapabilities,
    beneficiary: usize,
    params: ParamValues,
    invocation_overrides: Vec<(String, String)>,
    dependencies: Vec<Vec<usize>>,
    conditions: Vec<Vec<OnceLock<Result<bool, String>>>>,
}

impl Catalog {
    fn new(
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

    fn unit(&self, owner: usize) -> Unit<'_> {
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

    fn selection(&self, id: RoleId) -> params::SelectionParams {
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

    fn roles(&self, owner: usize) -> impl Iterator<Item = RoleId> {
        (0..self.unit(owner).artifacts().len()).map(move |index| RoleId { owner, index })
    }

    fn artifact(&self, id: RoleId) -> &Artifact {
        &self.unit(id.owner).artifacts()[id.index]
    }

    fn identity(&self, id: RoleId) -> RoleIdentity<'_> {
        let role = self.artifact(id);
        RoleIdentity {
            owner: self.unit(id.owner).plugin_name(),
            name: &role.frontmatter.name,
            source_path: &role.source_path,
        }
    }

    fn eligible(&self, id: RoleId) -> Result<bool, &str> {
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
                    compile::artifact_enabled_for(role, &self.host, values)
                        .map_err(|error| error.to_string())
                })
                .as_ref()
                .map_err(String::as_str)?
        {
            return Ok(false);
        }
        Ok(resolve(role, &self.host, Scope::for_unit(unit)).writes_file())
    }

    fn choose(&self, owner: usize, requested: &str) -> Result<RoleId, String> {
        self.unique(requested, self.candidates(owner, requested)?)
    }

    fn candidates(&self, owner: usize, requested: &str) -> Result<Candidates, String> {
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

    fn unique(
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

    fn qualified(&self, id: RoleId) -> String {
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

fn direct_dependencies(unit: Unit<'_>, units: &[Unit<'_>]) -> Vec<usize> {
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

fn role_project(project: &Project) -> Project {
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

fn marketplace_name(project: &Project) -> Option<&str> {
    project
        .collection
        .as_ref()?
        .marketplace
        .as_ref()
        .map(|m| m.name.as_str())
}

fn local_name<'a>(declared: &'a str, market: Option<&str>) -> Option<&'a str> {
    match declared.split_once('@') {
        Some((owner, named_market)) => (market == Some(named_market)).then_some(owner),
        None => Some(declared),
    }
}

struct RoleOutput {
    body: String,
    pins: RolePins,
}

#[derive(Default)]
struct DispatchResults {
    last_requests: Vec<DispatchRequest>,
    attempted: Vec<RoleId>,
    reached: Vec<(RoleId, RoleOutput)>,
    findings: Vec<(RoleId, Vec<Diagnostic>)>,
}

type Pending = Vec<(RoleId, Option<RoleOutput>)>;

#[derive(Clone)]
pub(crate) struct DispatchRun {
    pub(crate) inventory: Inventory,
    catalog: Arc<Catalog>,
    sources: SourceDiscovery,
    token_accounting: bool,
    stack: Vec<RoleId>,
    requests: Arc<Mutex<Vec<DispatchRequest>>>,
    pending: Arc<Mutex<Pending>>,
    results: Arc<Mutex<DispatchResults>>,
}

impl DispatchRun {
    pub(crate) fn role_path(&self, role: &str) -> Result<Option<String>, String> {
        let catalog = &self.catalog;
        let owner = self.stack.last().map_or(catalog.beneficiary, |id| id.owner);
        let candidates = catalog.candidates(owner, role)?;
        if candidates.eligible.is_empty() {
            return Ok(None);
        }
        let id = catalog.unique(role, candidates)?;
        let artifact = catalog.artifact(id);
        let resolved = resolve(
            artifact,
            &catalog.host,
            Scope::for_unit(catalog.unit(id.owner)),
        );
        let name = &artifact.frontmatter.name;
        if resolved.is_reference_file() {
            return Ok(Some(resolved.layout.path_template.replace("{name}", name)));
        }
        Ok(Some(
            crate::pipeline::emit::output_path(&resolved, name)
                .to_string_lossy()
                .replace('\\', "/"),
        ))
    }

    pub(crate) fn profile(&self, role: &str) -> Result<Value, String> {
        let catalog = &self.catalog;
        let owner = self.stack.last().map_or(catalog.beneficiary, |id| id.owner);
        let id = catalog.choose(owner, role)?;
        let unit = catalog.unit(id.owner);
        let artifact = catalog.artifact(id);
        let declared = &unit.info().parameters;
        let selection = catalog.selection(id);
        if let Some(error) = selection.error {
            return Err(error.to_string());
        }
        let params = selection.values;
        let view =
            overrides::select(artifact, catalog.host.id, declared, &params).map_err(|errors| {
                errors
                    .into_iter()
                    .map(|d| d.message)
                    .collect::<Vec<_>>()
                    .join(", ")
            })?;
        crate::profiles::for_reference(
            artifact,
            unit.info(),
            &catalog.host,
            Scope::for_unit(unit),
            &view,
        )
        .map(Value::from_serialize)
    }

    pub(crate) fn beneficiary(&self) -> Option<&str> {
        self.catalog.unit(self.catalog.beneficiary).plugin_name()
    }

    pub(crate) fn launch(&self, role: &str, site: &DispatchSite) -> Result<Value, Error> {
        let catalog = &self.catalog;
        self.requests
            .lock()
            .expect("dispatch graph poisoned")
            .push(DispatchRequest {
                role: role.to_owned(),
                caller: site.caller.clone(),
                source: site.source.clone(),
                host: site.host,
                beneficiary: catalog
                    .unit(catalog.beneficiary)
                    .plugin_name()
                    .map(str::to_owned),
            });
        let owner = self.stack.last().map_or(catalog.beneficiary, |id| id.owner);
        let id = catalog
            .choose(owner, role)
            .map_err(|reason| site.error(reason))?;
        let artifact = catalog.artifact(id);
        let name = &artifact.frontmatter.name;
        let resolved = resolve(
            artifact,
            &catalog.host,
            Scope::for_unit(catalog.unit(catalog.beneficiary)),
        );
        let reference = resolved
            .is_reference_file()
            .then(|| resolved.layout.path_template.replace("{name}", name));
        let mut fields = String::new();
        if reference.is_none() {
            append_json_field(&mut fields, "agent_type", name);
        }
        let pins = if reference.is_some() {
            self.reach(id, site)?
        } else {
            self.select_pins(id, site)?.1
        };
        if let Some(model) = &pins.model {
            append_json_field(&mut fields, "model", &model.value);
        }
        if let Some(effort) = &pins.effort {
            append_json_field(&mut fields, "reasoning_effort", &effort.value);
        }
        Ok(
            context! { reference, fields, flagship => pins.flagship, model => pins.model.is_some(), effort => pins.effort.is_some(), in_skill => site.in_skill },
        )
    }

    fn select_pins(
        &self,
        id: RoleId,
        site: &DispatchSite,
    ) -> Result<(ParamValues, RolePins), Error> {
        let catalog = &self.catalog;
        let unit = catalog.unit(id.owner);
        let artifact = catalog.artifact(id);
        let declared = &unit.info().parameters;
        let params = catalog.selection(id);
        let (selected, diagnostics) = overrides::select_for_diagnostics(
            artifact,
            catalog.host.id,
            declared,
            &params.values,
            &params.unresolved,
        );
        let resolved = resolve(artifact, &catalog.host, Scope::for_unit(unit));
        let mut findings = Vec::new();
        if resolved.is_reference_file() && params.error.is_none() {
            findings.extend(diagnostics.iter().cloned().map(|finding| {
                finding
                    .with_plugin(unit.plugin_name())
                    .with_project_source(&artifact.source_path, &catalog.project.root)
            }));
        }
        if let Some(view) = selected.as_ref().filter(|_| {
            resolved.is_reference_file() || diagnostics.is_empty() || params.error.is_some()
        }) {
            findings.extend(mapped_value_findings(
                &resolved,
                artifact,
                view,
                &catalog.project.root,
            ));
        }
        if !findings.is_empty() {
            let mut results = self.results.lock().expect("role lookup poisoned");
            // The host, beneficiary and invocation are fixed, so a role's findings repeat.
            if !results.findings.iter().any(|(known, _)| *known == id) {
                results.findings.push((id, findings));
            }
        }
        if let Some(error) = params.error {
            return Err(self.parameter_error(id, site, error));
        }
        let Some(view) = selected.filter(|_| diagnostics.is_empty()) else {
            let errors = diagnostics
                .into_iter()
                .map(|diag| diag.message)
                .collect::<Vec<_>>()
                .join(", ");
            return Err(site.error(format!("overrides for {}: {errors}", catalog.qualified(id))));
        };
        let mut pins = selected_role_pins(&resolved, artifact, &view, unit.info());
        if let Some(profile) = crate::profiles::resolve(artifact, unit.info(), &catalog.host, &view)
            .map_err(|error| site.error(error))?
        {
            profile.apply_pins(&mut pins, &catalog.host, &view);
        }
        Ok((params.values, pins))
    }

    fn parameter_error(&self, id: RoleId, site: &DispatchSite, error: WeftError) -> Error {
        let catalog = &self.catalog;
        let role = catalog.qualified(id);
        match error {
            diagnostic @ WeftError::ParamType { .. } if self.token_accounting => site
                .error(format!("parameters for {role}"))
                .with_source(DependencyParameterError {
                    owner: id.owner,
                    plugin: catalog
                        .unit(id.owner)
                        .plugin_name()
                        .expect("local dependency plugin")
                        .to_owned(),
                    host: catalog.host.id,
                    diagnostic,
                }),
            _ => site.error(format!("parameters for {role}: {error}")),
        }
    }

    fn cached_pins(&self, id: RoleId) -> Option<RolePins> {
        // The token source view can differ at each site, so reuse only that render's pending roles.
        if self.token_accounting {
            return None;
        }
        self.results
            .lock()
            .expect("role lookup poisoned")
            .reached
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, output)| output.pins.clone())
    }

    fn reach(&self, id: RoleId, site: &DispatchSite) -> Result<RolePins, Error> {
        let catalog = &self.catalog;
        {
            let mut results = self.results.lock().expect("role lookup poisoned");
            if !results.attempted.contains(&id) {
                results.attempted.push(id);
            }
        }
        if let Some(start) = self.stack.iter().position(|ancestor| *ancestor == id) {
            let cycle = self.stack[start..]
                .iter()
                .copied()
                .chain([id])
                .map(|role| catalog.qualified(role))
                .collect::<Vec<_>>()
                .join(" → ");
            return Err(site.error(format!("role dispatch cycle: {cycle}")));
        }
        if let Some(pins) = self.cached_pins(id) {
            return Ok(pins);
        }
        let position = {
            let mut pending = self.pending.lock().expect("dispatch graph poisoned");
            if let Some((_, Some(output))) = pending.iter().find(|(known, _)| *known == id) {
                return Ok(output.pins.clone());
            }
            let position = pending.len();
            pending.push((id, None));
            position
        };

        let (params, pins) = self.select_pins(id, site)?;
        let ctx = RenderCtx::with_sources(
            catalog.unit(id.owner),
            &catalog.host,
            &params,
            &self.sources,
        );
        let mut child = self.clone();
        child.stack.push(id);
        let body = compile::render_with_dispatch(catalog.artifact(id), &ctx, Some(&child))
            .map_err(|error| {
                let role = catalog.identity(id);
                let path = compile::relative_display(&catalog.project.root, role.source_path);
                site.error(format!(
                    "cannot render role {} ({path})",
                    catalog.qualified(id)
                ))
                .with_source(error)
            })?;
        self.pending.lock().expect("dispatch graph poisoned")[position].1 = Some(RoleOutput {
            body,
            pins: pins.clone(),
        });
        Ok(pins)
    }
}

fn selected_role_pins(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    view: &OverrideView,
    info: &crate::ir::ProjectInfo,
) -> RolePins {
    let fields = map_fields(resolved, artifact, view, &NoTransforms);
    let pin = |key| {
        let authored = view.leaf(key)?.clone();
        let value = fields
            .iter()
            .find(|(field, _)| field == key)?
            .1
            .as_str()?
            .to_owned();
        Some(RolePin {
            value,
            authored: Some(authored),
        })
    };
    let model = pin("model");
    let tier = crate::profiles::native_tier(
        info,
        resolved.host_id,
        model.as_ref().map(|pin| pin.value.as_str()),
    );
    RolePins {
        flagship: tier == "flagship",
        model,
        effort: pin("model_reasoning_effort"),
    }
}

#[derive(Clone)]
pub(crate) struct DispatchSite {
    pub host: &'static str,
    pub caller: String,
    pub source: String,
    pub in_skill: bool,
}

impl DispatchSite {
    pub(crate) fn error(&self, reason: impl std::fmt::Display) -> Error {
        Error::new(
            ErrorKind::InvalidOperation,
            format!(
                "{} dispatch from {} ({}): {reason}",
                self.host, self.caller, self.source
            ),
        )
    }
}

fn append_json_field(output: &mut String, key: &str, value: &str) {
    write!(output, ", \"{key}\": \"").expect("writing to a string");
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\0'..='\u{1f}' | '`' => {
                write!(output, "\\u{:04x}", u32::from(ch)).expect("writing to a string");
            },
            _ => output.push(ch),
        }
    }
    output.push('"');
}
