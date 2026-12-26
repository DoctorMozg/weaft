//! The `tokens` compile: which packages count, which roles they reach and what blocks them.

use super::host_build::{HostBuild, compile_output};
use super::input::{CompileInput, unit_supports_host};
use super::mode::{CompileMode, HostRun};
use super::output::TokenInventory;
use super::site::{ArtifactSite, UnitRender};
use super::stage::companions::validate_rejected_companions;
use super::stage::plugin_files::plan_plugin_files;
use super::stage::roles::publish_roles;
use super::state::TokenState;
use super::units::{compile_unit, compile_unit_artifacts};
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Plugin, Unit};
use weaft_core::pipeline::resolve::{Placement, Scope, resolve};
use weaft_core::plugin::files;
use weaft_core::render::{RoleLookup, has_direct_reference_dependency};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_targets::Target;

pub(crate) fn compile_token_roles(input: &CompileInput<'_>, target: &dyn Target) -> TokenInventory {
    let run = HostRun {
        input,
        target,
        mode: CompileMode::Tokens,
    };
    let mut build = HostBuild::new(CompileMode::Tokens, input.filter);
    let host = target.capabilities();
    let selected: Vec<_> = input
        .project
        .units()
        .into_iter()
        .map(|unit| {
            let placement = unit
                .plugin_name()
                .filter(|name| {
                    input.filter.includes(Some(name)) && unit_supports_host(unit, host.id)
                })
                .map(|_| TokenPlacement::for_unit(unit, host));
            (unit, placement)
        })
        .collect();
    build.preselect(&run, false);
    let mut errors = Vec::new();
    for (index, (unit, placement)) in selected.into_iter().enumerate() {
        if let Err(error) = compile_token_unit(&run, &mut build, index, unit, placement) {
            let tokens = build.built.tokens_mut();
            if let Some(name) = unit.plugin_name() {
                tokens.block_package(name);
            }
            tokens.clear_hook_errors();
            errors.push(error);
        }
    }
    let (relevant, mut gates, parameter_errors) = build
        .built
        .tokens
        .take()
        .expect("tokens compile")
        .finish(|name| build.built.emissions.has_package(name));
    let mut output = compile_output(&run, build, false);
    super::package::token_role_package_gates(input, target, &mut output, &relevant, &mut gates);
    let collisions = super::gate::token_role_collisions(&output, &relevant, &mut gates);
    output.diags.extend(collisions);
    TokenInventory {
        output,
        gates,
        parameter_errors,
        errors,
    }
}

#[derive(PartialEq, Eq)]
enum AnchorPlacement {
    None,
    NonHook,
    Hook,
    HookWithRootDependency,
}

struct TokenPlacement {
    anchor: AnchorPlacement,
    own_role: bool,
}

impl TokenPlacement {
    fn for_unit(unit: Unit<'_>, host: &HostCapabilities) -> Self {
        let mut non_hook = false;
        let mut hook = false;
        let mut own_role = false;
        for artifact in unit
            .artifacts()
            .iter()
            .filter(|a| a.frontmatter.targets.supports(host.id))
        {
            let resolved = resolve(artifact, host, Scope::for_unit(unit));
            match (resolved.placement, artifact.kind) {
                (Placement::Package, _) if resolved.is_reference_file() => own_role = true,
                (Placement::Package, ArtifactKind::Hook) => hook = true,
                (Placement::Package | Placement::Inline, _) => non_hook = true,
                _ => {},
            }
        }
        let anchor = if non_hook {
            AnchorPlacement::NonHook
        } else if !hook {
            AnchorPlacement::None
        } else if host.package.is_some_and(|p| p.plugin_files)
            && (unit.plugin.is_some_and(|plugin| {
                plugin
                    .root_files
                    .files
                    .select(host.id)
                    .any(|(logical, source)| source.is_some() && files::renders_markdown(logical))
            }) || unit.shared_resources().any(|resource| {
                resource.files.select(host.id).any(|(logical, source)| {
                    source.is_some()
                        && logical
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                })
            }))
            && has_direct_reference_dependency(unit, host)
        {
            AnchorPlacement::HookWithRootDependency
        } else {
            AnchorPlacement::Hook
        };
        Self { anchor, own_role }
    }
}

fn compile_token_unit(
    run: &HostRun<'_>,
    build: &mut HostBuild,
    index: usize,
    unit: Unit<'_>,
    placement: Option<TokenPlacement>,
) -> miette::Result<()> {
    let host = run.host();
    let (Some(plugin), Some(placement)) = (unit.plugin, placement) else {
        return compile_unit(run, build, index, unit);
    };
    let name = plugin.name.as_str();
    let parts = &mut build.built;
    let tokens = parts.tokens.as_mut().expect("tokens compile");
    record_token_root_names(tokens, &mut parts.diags, unit, plugin, host.id);

    // A selected site can make a beneficiary relevant even when its render later fails.
    let params = build.selection.take_params(index).unwrap_or_default();
    let roles = RoleLookup::for_tokens(unit, host, &params, run.input.overrides);
    let render = UnitRender {
        index,
        unit,
        ctx: roles.ctx_with_sources(run.input.sources()),
    };
    let hook_only_root = placement.anchor == AnchorPlacement::HookWithRootDependency;
    let role_relevant = placement.own_role || hook_only_root;
    if let Some(error) = build.selection.take_error(index) {
        // An eligible own role can surface coercion errors before a package is admitted.
        if role_relevant {
            let tokens = build.built.tokens_mut();
            tokens.mark_relevant(name);
            tokens
                .record_parameter_error(index, || error.wrap_err(format!("[{name}] {}", host.id)));
        }
        validate_failed_unit_skills(run, build, unit);
        return Ok(());
    }

    compile_unit_artifacts(run, build, index, unit, Some(&render))?;
    let has_anchor = build.built.emissions.has_package(name);
    let tokens = build.built.tokens_mut();
    // A hard rejection still admits prerequisite diagnostics for a potential root caller.
    let rejected_hook_prerequisite = hook_only_root && tokens.has_hook_errors();
    if placement.own_role {
        tokens.mark_relevant(name);
    }
    let artifact_anchor =
        has_anchor || placement.anchor == AnchorPlacement::NonHook || rejected_hook_prerequisite;
    plan_plugin_files(run, &mut build.built, unit, Some(&render), artifact_anchor)?;
    if hook_only_root {
        build.built.tokens_mut().mark_relevant(name);
    }
    build
        .roles
        .collect(build.built.tokens.as_mut(), unit, host, render.roles());

    let hook_errors = build.built.tokens_mut().admit_hook_errors(name);
    build.built.diags.extend(hook_errors);

    if build.built.emissions.has_package(name) {
        publish_roles(run, &mut build.built, &mut build.selection, &render)?;
        build.built.diags.extend(render.roles().take_warnings());
        build
            .roles
            .collect(build.built.tokens.as_mut(), unit, host, render.roles());
    }
    Ok(())
}

/// A unit whose parameters failed still checks its skills' companions.
fn validate_failed_unit_skills(run: &HostRun<'_>, build: &mut HostBuild, unit: Unit<'_>) {
    let host = run.host();
    for skill in unit
        .skills()
        .filter(|skill| skill.frontmatter.targets.supports(host.id))
    {
        let resolved = resolve(skill, host, Scope::for_unit(unit));
        let site = ArtifactSite {
            unit,
            artifact: skill,
            resolved,
        };
        let selection_failed = build.selection.has_errors();
        validate_rejected_companions(
            run.mode,
            run.input.sources(),
            &site,
            selection_failed,
            &mut build.built.diags,
        );
    }
}

fn record_token_root_names(
    tokens: &mut TokenState,
    diags: &mut Vec<Diagnostic>,
    unit: Unit<'_>,
    plugin: &Plugin,
    host: &'static str,
) {
    let root_files = &plugin.root_files.files;
    if !root_files.errors.is_empty()
        || unit
            .shared_resources()
            .any(|resource| !resource.files.errors.is_empty())
    {
        tokens.block_package(&plugin.name);
    }
    diags.extend(root_files.diagnostics(unit, &plugin.dir, Some(host)));
}

#[cfg(test)]
#[path = "token_inventory_tests.rs"]
mod tests;
