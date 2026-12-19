//! Render role prompts reached by portable Codex delegation.

use super::pipeline::{CompileInput, source_entry, unit_params};
use miette::{WrapErr, bail};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_core::compile::{self, RenderCtx};
use weaft_core::operations::Inventory;
use weaft_core::plugin::package_root;
use weaft_targets::{ArtifactEmission, EmittedFile, Target};

pub(super) fn render(
    input: &CompileInput<'_>,
    target: &dyn Target,
    inventory: &Inventory,
) -> miette::Result<Vec<ArtifactEmission>> {
    let units = input.project.units();
    let mut claims = BTreeMap::<PathBuf, String>::new();
    let mut files = Vec::new();
    loop {
        let mut reached = inventory.take_roles();
        if reached.is_empty() {
            break;
        }
        reached.sort_unstable();
        for (beneficiary, owner, name) in reached {
            let path = package_root(&beneficiary)
                .join("roles")
                .join(format!("{name}.md"));
            if let Some(previous) = claims.get(&path) {
                if previous != &owner {
                    bail!(
                        "Codex role path {} in plugin {beneficiary} is claimed by plugins {previous} and {owner}",
                        super::build::normalize_separators(&path)
                    );
                }
                continue;
            }
            claims.insert(path.clone(), owner.clone());
            let unit = units
                .iter()
                .copied()
                .find(|unit| unit.plugin_name() == Some(owner.as_str()))
                .ok_or_else(|| miette::miette!("missing source plugin {owner} for role {name}"))?;
            let role = unit
                .agents()
                .find(|role| {
                    role.frontmatter.name == name && role.frontmatter.targets.supports(target.id())
                })
                .ok_or_else(|| miette::miette!("missing Codex role {name} in plugin {owner}"))?;
            let context = || {
                format!(
                    "rendering Codex role {} from plugin {owner} for plugin {beneficiary}",
                    role.source_path.display()
                )
            };
            target.validate_artifact(role).wrap_err_with(context)?;
            let params = unit_params(unit, input.overrides).wrap_err_with(context)?;
            let ctx = RenderCtx::for_unit(unit, target.capabilities(), &params);
            let branch = inventory.for_beneficiary(&beneficiary);
            let body = compile::render_with_inventory(role, &ctx, Some(&branch))
                .map_err(miette::Report::from)
                .wrap_err_with(context)?;
            let mut file = EmittedFile::text(path, body);
            file.plugin = Some(beneficiary);
            files.push(ArtifactEmission {
                file,
                source: source_entry(role, ctx.project_root)?,
            });
        }
    }
    Ok(files)
}
