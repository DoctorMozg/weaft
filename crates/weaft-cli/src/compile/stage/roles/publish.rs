//! Publishing the roles a plugin's package carries.

use super::collect::role_source;
use crate::compile::locations::{source_entry, validate_zip_layout_name};
use crate::compile::mode::{CompileMode, HostRun};
use crate::compile::site::{ArtifactSite, CompanionPlan, UnitRender};
use crate::compile::stage::render::render_artifact;
use crate::compile::state::{Built, Selection};
use std::collections::BTreeSet;
use std::path::Path;
use weaft_core::pipeline::guards::{GuardCheckInput, check_guards};
use weaft_core::pipeline::overrides::{ClaudeActivationCandidates, OverrideView};
use weaft_core::pipeline::resolve::{Scope, resolve};

/// Render the package's own role files and emit the roles its dependencies reach.
pub(in crate::compile) fn publish_roles(
    run: &HostRun<'_>,
    built: &mut Built,
    selection: &mut Selection,
    render: &UnitRender<'_>,
) -> miette::Result<()> {
    let host = run.host();
    if !host.has_reference_roles() {
        return Ok(());
    }
    let own_outputs = publish_own_roles(run, built, selection, render)?;
    publish_reached_roles(run, built, render, &own_outputs)
}

/// Render the package's own role files; the source paths of those that emitted.
fn publish_own_roles<'u>(
    run: &HostRun<'_>,
    built: &mut Built,
    selection: &mut Selection,
    render: &UnitRender<'u>,
) -> miette::Result<BTreeSet<&'u Path>> {
    let host = run.host();
    let (index, unit) = (render.index, render.unit);
    let zip = run.mode == CompileMode::Zip;
    let mut own_outputs = BTreeSet::new();
    for (position, artifact) in unit.artifacts().iter().enumerate() {
        let resolved = resolve(artifact, host, Scope::for_unit(unit));
        if !resolved.is_reference_file() || !artifact.frontmatter.targets.supports(host.id) {
            continue;
        }
        let Some(view) = selection.take_view(index, position) else {
            continue;
        };
        if render
            .roles()
            .reached()
            .iter()
            .any(|role| role.identity.source_path == artifact.source_path)
        {
            continue;
        }
        validate_zip_layout_name(zip, artifact, &resolved)?;
        let site = ArtifactSite {
            unit,
            artifact,
            resolved,
        };
        if matches!(
            render_artifact(run, built, &site, &view, render)?,
            CompanionPlan::Select(_)
        ) {
            own_outputs.insert(artifact.source_path.as_path());
            built
                .emissions
                .mark_role_emitted(artifact.source_path.clone());
            if run.mode != CompileMode::Tokens {
                let claude_activation = ClaudeActivationCandidates::default();
                for diag in check_guards(&GuardCheckInput {
                    resolved: &site.resolved,
                    host,
                    artifact,
                    view: &view,
                    claude_activation: &claude_activation,
                    root: &unit.project.root,
                }) {
                    built.role_guards.record(diag, None);
                }
            }
        }
    }
    Ok(own_outputs)
}

/// Emit the roles the package's dependencies reach, unless its own files already did.
fn publish_reached_roles(
    run: &HostRun<'_>,
    built: &mut Built,
    render: &UnitRender<'_>,
    own_outputs: &BTreeSet<&Path>,
) -> miette::Result<()> {
    let host = run.host();
    let unit = render.unit;
    let zip = run.mode == CompileMode::Zip;
    for role in render.roles().reached() {
        if own_outputs.contains(role.identity.source_path) {
            continue;
        }
        let (owner_unit, artifact) = role_source(unit.project, role.identity);
        let resolved = resolve(
            artifact,
            host,
            Scope::Package {
                plugin: role.beneficiary,
            },
        );
        validate_zip_layout_name(zip, artifact, &resolved)?;
        let framed = run
            .target
            .frame_artifact(&resolved, Default::default(), &role.body);
        let file = run
            .target
            .emit_artifact(&resolved, role.identity.name, framed);
        built
            .emissions
            .push_emitted(&resolved, file, source_entry(artifact, &unit.project.root)?);
        built
            .emissions
            .mark_role_emitted(artifact.source_path.clone());
        if run.mode != CompileMode::Tokens {
            let owner_resolved = resolve(artifact, host, Scope::for_unit(owner_unit));
            let beneficiary = role
                .beneficiary
                .filter(|name| Some(*name) != owner_unit.plugin_name());
            let empty_view = OverrideView::empty();
            let claude_activation = ClaudeActivationCandidates::default();
            for diag in check_guards(&GuardCheckInput {
                resolved: &owner_resolved,
                host,
                artifact,
                view: &empty_view,
                claude_activation: &claude_activation,
                root: &unit.project.root,
            }) {
                built.role_guards.record(diag, beneficiary);
            }
        }
    }
    Ok(())
}
