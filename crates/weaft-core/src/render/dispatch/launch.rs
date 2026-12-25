//! Launching a role: a reference role is rendered, and its body can dispatch again.

use super::super::artifact::render_with_dispatch;
use super::super::context::RenderCtx;
use super::model::{DispatchRequest, DispatchSite, RoleId, RoleOutput};
use super::run::DispatchRun;
use crate::pipeline::resolve::{Scope, resolve};
use crate::profiles::RolePins;
use minijinja::{Error, Value, context};
use std::fmt::Write as _;

impl DispatchRun {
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
