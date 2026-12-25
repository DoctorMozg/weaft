//! A host and beneficiary's lookup, reused across their rendered entry points.

use super::super::context::RenderCtx;
use super::super::operations::Inventory;
use super::catalog::Catalog;
use super::model::{DispatchRequest, DispatchResults, ReachedRole, RoleFinding, RoleIdentity};
use super::run::DispatchRun;
use crate::companions::SourceDiscovery;
use crate::diag::{Diagnostic, WeftError};
use crate::ir::Unit;
use crate::params::ParamValues;
use std::ops::Deref;
use std::sync::{Arc, Mutex, OnceLock};
use weaft_hosts::capability::HostCapabilities;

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

    /// The context for rendering `unit`'s artifacts with the default sources of its project.
    #[must_use]
    pub fn ctx(&self) -> ScopedCtx<'a> {
        self.ctx_with_sources(&SourceDiscovery::new(self.unit.project))
    }

    /// The context for rendering with `sources`; its unit, host and parameters are the lookup's own.
    #[must_use]
    pub fn ctx_with_sources(&self, sources: &SourceDiscovery) -> ScopedCtx<'a> {
        ScopedCtx(RenderCtx::with_sources(
            self.unit,
            self.host,
            self.params,
            sources,
        ))
    }

    fn accepts(&self, ctx: &ScopedCtx<'_>) -> bool {
        ctx.host.id == self.host.id
            && ctx.project_root == self.unit.project.root
            && ctx.source_dir == self.unit.source_dir()
            && ctx.params == self.params
    }

    /// # Panics
    /// If `ctx` was built by the lookup of another unit, host or parameter set.
    pub(in crate::render) fn render<T>(
        &self,
        ctx: &ScopedCtx<'_>,
        render: impl FnOnce(Option<&DispatchRun>) -> Result<T, WeftError>,
    ) -> Result<T, WeftError> {
        assert!(
            self.accepts(ctx),
            "render context was built by the lookup of another unit, host or parameter set"
        );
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

/// A render context only a [`RoleLookup`] can build, so callers can't assemble a pair that
/// disagrees. An [isolated](RoleLookup::isolated) copy of the lookup accepts it too.
#[derive(Debug, Clone)]
pub struct ScopedCtx<'a>(RenderCtx<'a>);

impl<'a> Deref for ScopedCtx<'a> {
    type Target = RenderCtx<'a>;

    fn deref(&self) -> &RenderCtx<'a> {
        &self.0
    }
}
