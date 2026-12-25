//! One render's dispatch graph: the state it collects and what can be asked about a role.

use super::super::inventory::Inventory;
use super::catalog::Catalog;
use super::model::{
    DependencyParameterError, DispatchRequest, DispatchResults, DispatchSite, Pending, RoleId,
};
use crate::companions::SourceDiscovery;
use crate::diag::WeftError;
use crate::ir::Artifact;
use crate::params::ParamValues;
use crate::pipeline::map::{NoTransforms, map_fields, mapped_value_findings};
use crate::pipeline::overrides::{self, OverrideView};
use crate::pipeline::resolve::{Resolved, Scope, resolve};
use crate::profiles::{RolePin, RolePins};
use minijinja::{Error, Value};
use std::sync::{Arc, Mutex};
use weaft_hosts::capability::HostCapabilities;

#[derive(Clone)]
pub(crate) struct DispatchRun {
    pub(crate) inventory: Inventory,
    pub(super) catalog: Arc<Catalog>,
    pub(super) sources: SourceDiscovery,
    pub(super) token_accounting: bool,
    pub(super) stack: Vec<RoleId>,
    pub(super) requests: Arc<Mutex<Vec<DispatchRequest>>>,
    pub(super) pending: Arc<Mutex<Pending>>,
    pub(super) results: Arc<Mutex<DispatchResults>>,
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

    pub(super) fn select_pins(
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
        let mut pins = selected_role_pins(&resolved, artifact, &view, unit.info(), &catalog.host);
        if let Some(profile) = crate::profiles::resolve(artifact, unit.info(), &catalog.host, &view)
            .map_err(|error| site.error(error))?
        {
            profile.apply_pins(&mut pins, &catalog.host, &view);
        }
        Ok((params.values, pins))
    }

    pub(super) fn parameter_error(
        &self,
        id: RoleId,
        site: &DispatchSite,
        error: WeftError,
    ) -> Error {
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
}

pub(super) fn selected_role_pins(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    view: &OverrideView,
    info: &crate::ir::ProjectInfo,
    host: &HostCapabilities,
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
    let tier =
        crate::profiles::native_tier(info, host, model.as_ref().map(|pin| pin.value.as_str()));
    RolePins {
        flagship: tier == "flagship",
        model,
        effort: crate::profiles::effort_field(host).and_then(pin),
    }
}
