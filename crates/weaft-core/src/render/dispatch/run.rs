//! One render's dispatch graph: launching a role renders it, which can dispatch again.

use super::super::artifact::render_with_dispatch;
use super::super::context::RenderCtx;
use super::super::operations::Inventory;
use super::catalog::Catalog;
use super::model::{
    DependencyParameterError, DispatchRequest, DispatchResults, DispatchSite, Pending, RoleId,
    RoleOutput,
};
use crate::companions::SourceDiscovery;
use crate::diag::WeftError;
use crate::ir::Artifact;
use crate::params::ParamValues;
use crate::pipeline::map::{NoTransforms, map_fields, mapped_value_findings};
use crate::pipeline::overrides::{self, OverrideView};
use crate::pipeline::resolve::{Resolved, Scope, resolve};
use crate::profiles::{RolePin, RolePins};
use minijinja::{Error, Value, context};
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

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
        let mut pins = selected_role_pins(&resolved, artifact, &view, unit.info());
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

    pub(super) fn cached_pins(&self, id: RoleId) -> Option<RolePins> {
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

    pub(super) fn reach(&self, id: RoleId, site: &DispatchSite) -> Result<RolePins, Error> {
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
        // The role's own body can dispatch again, so this closes the render loop.
        let body =
            render_with_dispatch(catalog.artifact(id), &ctx, Some(&child)).map_err(|error| {
                let role = catalog.identity(id);
                let path = crate::fs::relative_display(&catalog.project.root, role.source_path);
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

pub(super) fn selected_role_pins(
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

pub(super) fn append_json_field(output: &mut String, key: &str, value: &str) {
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
