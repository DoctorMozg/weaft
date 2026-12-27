//! The unit loop: each unit's artifacts through the stages, in order.

use super::findings::target_skipped;
use super::host_build::HostBuild;
use super::input::unit_supports_host;
use super::mode::{CompileMode, HostRun};
use super::name_findings::failed_host_companion_names;
use super::output::CompileFailure;
use super::preselect::should_render;
use super::site::{ArtifactSite, UnitRender};
use super::stage::companions::{
    reserve_artifact, validate_companions, validate_rejected_companions,
};
use super::stage::hooks::publish_hooks;
use super::stage::intake::{accept_artifact, record_artifact};
use super::stage::native_hooks::plan_native_hooks;
use super::stage::plugin_files::{plan_declared_files, plan_plugin_files};
use super::stage::roles::{publish_roles, reserve_roles};
use super::state::Built;
use weaft_core::fs;
use weaft_core::ir::Unit;
use weaft_core::pipeline::resolve::{Placement, Scope, resolve};
use weaft_core::render::RoleLookup;
use weaft_hosts::kind::ArtifactKind;

/// Preselect the host, then compile its units in order if the root file names allow it.
pub(super) fn compile_units(
    run: &HostRun<'_>,
    build: &mut HostBuild,
    named: bool,
) -> Result<(), CompileFailure> {
    // Selection is independent of plugin-root files, so their name errors keep its findings.
    build.preselect(run, run.mode != CompileMode::Lint);
    let params_failed = build.selection.has_errors();
    let compiled = if named {
        // Skipped units would have raised their parameter errors lazily (ADR-0030 D6).
        build.selection.pop_first_error().map_or(Ok(()), Err)
    } else {
        run.input
            .project
            .units()
            .into_iter()
            .enumerate()
            .try_for_each(|(index, unit)| compile_unit(run, build, index, unit))
    };
    compiled.map_err(|error| {
        let mut failure = build.failure(run.input, error);
        if params_failed {
            failure
                .diags
                .extend(failed_host_companion_names(run.input, run.host()));
        }
        failure
    })
}

/// Compile one unit's artifacts for the target: skip narrowed plugin hosts (warning `WLP012` on
/// `--target`), plan asset copies for every `writes_file()` skill (including excluded plugins for
/// the gate), skip non-merged artifacts of excluded plugins without rendering, and resolve
/// parameters lazily only when the unit renders at least one artifact on this host.
pub(super) fn compile_unit(
    run: &HostRun<'_>,
    build: &mut HostBuild,
    index: usize,
    unit: Unit<'_>,
) -> miette::Result<()> {
    // Lint and tokens preserve independent units when one unit cannot render.
    if matches!(run.mode, CompileMode::Tokens | CompileMode::Lint)
        && build.selection.take_error(index).is_some()
    {
        return Ok(());
    }
    let host = run.host();
    let params = build.selection.take_params(index);
    let render = params.as_ref().map(|params| {
        let roles = RoleLookup::new(unit, host, params, run.input.overrides);
        UnitRender {
            index,
            unit,
            ctx: roles.ctx_with_sources(run.input.sources()),
        }
    });
    let result = compile_unit_artifacts(run, build, index, unit, render.as_ref()).and_then(
        |reserves_package| {
            if let Some(error) = build.selection.take_error(index) {
                return Err(error);
            }
            publish_package(run, build, unit, render.as_ref(), reserves_package)
        },
    );
    if let Some(render) = render {
        build.built.diags.extend(render.roles().take_warnings());
        build
            .roles
            .collect(build.built.tokens.as_mut(), unit, host, render.roles());
    }
    result
}

/// Plan an included plugin's package files and roles, or reserve an excluded one's paths.
fn publish_package(
    run: &HostRun<'_>,
    build: &mut HostBuild,
    unit: Unit<'_>,
    render: Option<&UnitRender<'_>>,
    reserves_package: bool,
) -> miette::Result<()> {
    let Some(name) = unit.plugin_name() else {
        return Ok(());
    };
    if !unit_supports_host(unit, run.host().id) {
        return Ok(());
    }
    if run.input.filter.includes(Some(name)) {
        let artifact_anchor = build.built.emissions.has_package(name);
        plan_plugin_files(run, &mut build.built, unit, render, artifact_anchor)?;
        let packaged = build.built.emissions.has_package(name);
        plan_declared_files(run, &mut build.built, unit, packaged)?;
        if packaged {
            let render = render.expect("package was rendered");
            publish_roles(run, &mut build.built, &mut build.selection, render)?;
        }
    } else {
        plan_plugin_files(run, &mut build.built, unit, None, reserves_package)?;
        let packaged = reserves_package
            || (run.host().package.is_some_and(|spec| spec.workflows)
                && unit
                    .plugin
                    .is_some_and(|p| !p.root_files.workflows.is_empty()));
        plan_declared_files(run, &mut build.built, unit, packaged)?;
        if packaged {
            reserve_roles(&mut build.built.emissions, unit, run.host())?;
        }
    }
    Ok(())
}

pub(super) fn compile_unit_artifacts(
    run: &HostRun<'_>,
    build: &mut HostBuild,
    index: usize,
    unit: Unit<'_>,
    render: Option<&UnitRender<'_>>,
) -> miette::Result<bool> {
    let host = run.host();
    // Discover companions before walking assets, so a file added in between can't join them.
    let sources = run.input.sources();
    let plugin = unit.plugin_name();
    let included = run.input.filter.includes(plugin);
    let host_enabled = unit_supports_host(unit, host.id);
    if let Some(plugin) = plugin.filter(|_| !host_enabled && run.input.explicit_target) {
        build.built.diags.push(target_skipped(plugin, host.id));
    }
    let mut unit_assets = (host_enabled && host.supports_assets && run.mode != CompileMode::Zip)
        .then(|| fs::list_assets(unit.source_dir()))
        .transpose()?;
    let native_hooks = host_enabled && plan_native_hooks(run, &mut build.built, unit);
    let mut reserves_package = native_hooks;
    for (position, artifact) in unit.artifacts().iter().enumerate() {
        if native_hooks && artifact.kind == ArtifactKind::Hook {
            continue;
        }
        let resolved = resolve(artifact, host, Scope::for_unit(unit));
        if resolved.is_reference_file() {
            continue;
        }
        let site = ArtifactSite {
            unit,
            artifact,
            resolved,
        };
        let Built {
            emissions, diags, ..
        } = &mut build.built;
        let supported = host_enabled && artifact.frontmatter.targets.supports(run.target.id());
        if supported {
            reserves_package |=
                matches!(resolved.placement, Placement::Package | Placement::Inline);
            record_artifact(run, &site, &mut unit_assets, emissions, diags)?;
        }
        if !supported || !should_render(&resolved, included, plugin.is_some()) {
            if included && !build.selection.has_errors() {
                validate_companions(run.mode, sources, &site, false, diags)?;
            } else if !included && supported && resolved.writes_file() {
                reserve_artifact(run.mode, sources, &site, emissions, diags)?;
            }
            continue;
        }
        // Selection, rendering and a hook package's root files all use the unit's parameters.
        let render = render.ok_or_else(|| {
            build
                .selection
                .take_error(index)
                .expect("unit was preselected")
        })?;
        render_site(run, build, &site, render, position)?;
    }
    Ok(reserves_package)
}

/// Render one artifact that should render, unless its override view was rejected.
fn render_site(
    run: &HostRun<'_>,
    build: &mut HostBuild,
    site: &ArtifactSite<'_>,
    render: &UnitRender<'_>,
    position: usize,
) -> miette::Result<()> {
    let Some(view) = build.selection.take_view(render.index, position) else {
        let selection_failed = build.selection.has_errors();
        validate_rejected_companions(
            run.mode,
            run.input.sources(),
            site,
            selection_failed,
            &mut build.built.diags,
        );
        return Ok(());
    };
    if !accept_artifact(run, &mut build.built.diags, site, &view)? {
        if run.mode == CompileMode::Tokens {
            let selection_failed = build.selection.has_errors();
            validate_rejected_companions(
                run.mode,
                run.input.sources(),
                site,
                selection_failed,
                &mut build.built.diags,
            );
        }
        return Ok(());
    }
    if site.artifact.kind == ArtifactKind::Hook {
        return publish_hooks(run, &mut build.built, site);
    }
    let selection_failed = build.selection.has_errors();
    build
        .companions(run)
        .render_with_companions(site, &view, render, selection_failed)
}
