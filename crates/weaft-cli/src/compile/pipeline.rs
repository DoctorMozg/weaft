//! The per-target compile driver shared by `build`, `preview`, `lint` and `tokens`.

use self::CompanionPreparation::{Render, Reserve, Validate};
use super::findings::{
    artifact_render_message, dependency_role_findings, for_beneficiary, nested_render_error,
};
use super::input::{CompileInput, unit_supports_host};
use super::merge::{Member, MemberKind, check_hard_bytes, merge_and_check};
use super::output::{
    AssetCopy, Companion, CompileFailure, CompileOutput, GateEntry, TokenInventory, Unrendered,
};
use super::plugin_filter::PluginFilter;
use super::state::{
    Emissions, LintState, RoleFindings, Selection, TokenState, retain_dependency_parameter_error,
};
use super::withhold::withholds_target;
use crate::output::archive::inventory::FileOrigin;
use crate::paths::{file_mode, filesystem_member_path, normalize_separators};
use miette::{IntoDiagnostic, WrapErr, bail};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error as _;
use std::path::{Path, PathBuf};
use weaft_core::companions::{self, CompanionCandidate, CompanionFinding, SourceDiscovery};
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::fs;
use weaft_core::ir::{Artifact, Project, Unit, package_root};
use weaft_core::params::{self, ParamValues, SelectionParams};
use weaft_core::pipeline::emit::output_path;
use weaft_core::pipeline::map::{map_fields, mapped_value_findings};
use weaft_core::pipeline::overrides::{self, OverrideView};
use weaft_core::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use weaft_core::plugin::{diags, files};
use weaft_core::render::{self, CompanionRender, RenderCtx, ScopedCtx};
use weaft_core::render::{RoleIdentity, RoleLookup, has_direct_reference_dependency};
use weaft_core::variants::VariantInventory;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{self, Rule};
use weaft_hosts::sourcemap::{SourceEntry, SourceMapOmitted};
use weaft_targets::{InlineArtifact, Target};

/// Rules emitted by [`compile_target`] that `weaft lint` already owns through its core passes
/// (`lint/targets.rs`), so lint drops the compile copies from [`finish_target`] instead of
/// double-reporting them (plan "Diagnostic ownership", alignment A4).
pub(crate) const COMPILE_OWNED: &[&Rule] = &[&rules::WLP001, &rules::WLP004, &rules::WLP014];

/// The generic pipeline driver: drive resolve → render → map → serialize → emit over every
/// artifact of every unit for one target (ADR-0001).
///
/// For each artifact the project compiles for this host:
/// - `resolve` decides the disposition. A `Drop` raises one warning naming the artifact and the
///   host (the matrix-driven drop that replaces v1's hardcoded backend skips) and emits no file.
/// - `Native`/`Fold` flow through `render` (core, with the unit's [`RenderCtx`] and parameters) →
///   `map_fields` (core, with the host's transform set) → `Target::frame_artifact` (targets) →
///   `Target::emit_artifact` (targets, path from the matrix layout). Each emitted file is tagged
///   with its cell's budget + host id for the byte check.
///
/// The returned [`TaggedSpec`](super::merge::TaggedSpec)s are merged and byte-checked by `merge_and_check`.
/// Per-target working buffers accumulated across units.
#[derive(Default)]
struct TargetAcc<'a> {
    mode: CompileMode,
    // Findings are owned here and handed to the helpers that report, so their order stays visible.
    diags: Vec<Diagnostic>,
    selection: Selection,
    emissions: Emissions,
    role_findings: RoleFindings,
    lint: Option<LintState<'a>>,
    tokens: Option<TokenState>,
}

impl<'a> TargetAcc<'a> {
    fn new(mode: CompileMode, filter: &'a PluginFilter) -> Self {
        Self {
            mode,
            lint: (mode == CompileMode::Lint).then(|| LintState::new(filter)),
            tokens: (mode == CompileMode::Tokens).then(TokenState::default),
            ..Self::default()
        }
    }

    fn tokens_mut(&mut self) -> &mut TokenState {
        self.tokens.as_mut().expect("tokens compile")
    }

    fn is_token_relevant(&self, plugin: &str) -> bool {
        self.tokens
            .as_ref()
            .is_some_and(|tokens| tokens.is_relevant(plugin))
    }

    /// A relevant package blocks on hook errors; they report only then.
    fn admit_token_hook_errors(&mut self, plugin: &str) {
        let tokens = self.tokens_mut();
        let errors = tokens.take_hook_errors();
        if tokens.is_relevant(plugin) && !errors.is_empty() {
            tokens.block_package(plugin);
            self.diags.extend(errors);
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum CompileMode {
    #[default]
    Build,
    Zip,
    Lint,
    Tokens,
}

impl CompileMode {
    fn collects_render_errors(self) -> bool {
        matches!(self, Self::Lint | Self::Tokens)
    }
}

#[derive(Clone, Copy)]
enum CompanionPlan<'a, 'ctx> {
    Reserve,
    Select(&'a UnitRender<'ctx>),
    Diagnose(&'a UnitRender<'ctx>),
}

struct UnitRender<'a> {
    unit: Unit<'a>,
    ctx: ScopedCtx<'a>,
}

impl<'a> UnitRender<'a> {
    fn attempted_dependency(&self, name: &str) -> bool {
        self.roles()
            .attempted()
            .iter()
            .any(|role| role.owner != Some(name))
    }

    fn roles(&self) -> &RoleLookup<'a> {
        self.ctx.lookup()
    }

    fn site(&self, isolated: bool) -> ScopedCtx<'a> {
        if isolated {
            self.ctx.isolated()
        } else {
            self.ctx.clone()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompanionPreparation {
    Reserve,
    Render,
    Validate,
}

struct PreparedCompanions {
    skill_dir: Option<PathBuf>,
    variants: VariantInventory<CompanionCandidate>,
}

struct RenderedCompanion {
    bytes: Vec<u8>,
    findings: Vec<CompanionFinding>,
}

pub(crate) fn compile_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> Result<CompileOutput, CompileFailure> {
    compile(input, target, CompileMode::Build)
}

pub(crate) fn compile_zip_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> Result<CompileOutput, CompileFailure> {
    compile(input, target, CompileMode::Zip)
}

pub(crate) fn compile_lint_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> Result<CompileOutput, CompileFailure> {
    compile(input, target, CompileMode::Lint)
}

pub(crate) fn compile_token_roles(input: &CompileInput<'_>, target: &dyn Target) -> TokenInventory {
    let mut acc = TargetAcc::new(CompileMode::Tokens, input.filter);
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
    acc.preselect(input, target, false);
    let mut errors = Vec::new();
    for (index, (unit, placement)) in selected.into_iter().enumerate() {
        if let Err(error) = compile_token_unit(input, (index, unit, placement), target, &mut acc) {
            let tokens = acc.tokens_mut();
            if let Some(name) = unit.plugin_name() {
                tokens.block_package(name);
            }
            tokens.clear_hook_errors();
            errors.push(error);
        }
    }
    let (relevant, mut gates, parameter_errors) = acc
        .tokens
        .take()
        .expect("tokens compile")
        .finish(|name| acc.emissions.has_package(name));
    let mut output = compile_output(input, target, acc, false);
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
    input: &CompileInput<'_>,
    (index, unit, placement): (usize, Unit<'_>, Option<TokenPlacement>),
    target: &dyn Target,
    acc: &mut TargetAcc,
) -> miette::Result<()> {
    let host = target.capabilities();
    let (Some(plugin), Some(placement)) = (unit.plugin, placement) else {
        return compile_unit(input, (index, unit), target, acc);
    };
    let name = plugin.name.as_str();
    let tokens = acc.tokens.as_mut().expect("tokens compile");
    record_token_root_names(tokens, &mut acc.diags, (unit, plugin, host.id));

    // A selected site can make a beneficiary relevant even when its render later fails.
    let params = acc.selection.take_params(index).unwrap_or_default();
    let roles = RoleLookup::for_tokens(unit, host, &params, input.overrides);
    let render = UnitRender {
        unit,
        ctx: roles.ctx_with_sources(input.sources()),
    };
    let hook_only_root = placement.anchor == AnchorPlacement::HookWithRootDependency;
    let role_relevant = placement.own_role || hook_only_root;
    if let Some(error) = acc.selection.take_error(index) {
        // An eligible own role can surface coercion errors before a package is admitted.
        if role_relevant {
            let tokens = acc.tokens_mut();
            tokens.mark_relevant(name);
            tokens
                .record_parameter_error(index, || error.wrap_err(format!("[{name}] {}", host.id)));
        }
        for skill in unit
            .skills()
            .filter(|skill| skill.frontmatter.targets.supports(host.id))
        {
            let resolved = resolve(skill, host, Scope::for_unit(unit));
            acc.validate_rejected_artifact_companions(unit, skill, &resolved, input.sources());
        }
        return Ok(());
    }

    compile_unit_artifacts(input, (index, unit), target, acc, Some(&render))?;
    let has_anchor = acc.emissions.has_package(name);
    let tokens = acc.tokens_mut();
    // A hard rejection still admits prerequisite diagnostics for a potential root caller.
    let rejected_hook_prerequisite = hook_only_root && tokens.has_hook_errors();
    if placement.own_role {
        tokens.mark_relevant(name);
    }
    if has_anchor || placement.anchor == AnchorPlacement::NonHook || rejected_hook_prerequisite {
        acc.plan_plugin_files(unit, host, Some(&render), true)?;
    }
    if hook_only_root {
        acc.tokens_mut().mark_relevant(name);
    }
    acc.collect_role_findings(unit, host, render.roles());

    acc.admit_token_hook_errors(name);

    if has_anchor {
        acc.publish_roles((index, unit), target, &render)?;
        acc.diags.extend(render.roles().take_warnings());
        acc.collect_role_findings(unit, host, render.roles());
    }
    Ok(())
}

fn compile(
    input: &CompileInput<'_>,
    target: &dyn Target,
    mode: CompileMode,
) -> Result<CompileOutput, CompileFailure> {
    let mut acc = TargetAcc::new(mode, input.filter);

    let selected = input.select_guarded_artifacts(
        target.capabilities(),
        &mut acc.diags,
        mode == CompileMode::Lint,
    );
    let scoped = selected.as_ref().map(|project| input.for_project(project));
    let input = scoped.as_ref().unwrap_or(input);
    let invalid_condition = mode != CompileMode::Lint && !acc.diags.is_empty();
    // Queue selected plugins' root name errors before any build render can hide them.
    acc.diags.extend(root_name_findings(input, target));
    let named = !mode.collects_render_errors() && acc.diags.iter().any(Diagnostic::is_error);
    compile_units(input, target, &mut acc, named)?;
    if invalid_condition {
        return Err(acc.failure(
            input.filter,
            miette::miette!("invalid artifact condition on {}", target.id()),
        ));
    }
    Ok(compile_output(input, target, acc, named))
}

fn compile_output(
    input: &CompileInput<'_>,
    target: &dyn Target,
    mut acc: TargetAcc,
    named: bool,
) -> CompileOutput {
    if !named {
        let unrepresented =
            unrepresented_role_findings(&acc.emissions, input, target.capabilities());
        acc.diags.extend(unrepresented);
    }

    let emits_packages = input.project.is_collection() && !named && acc.mode != CompileMode::Tokens;
    if emits_packages {
        acc.emissions.retain_emitted_package_paths();
    }

    let mut out = acc.emissions.into_output(
        (input.project.is_collection(), target.capabilities()),
        acc.diags,
        acc.role_findings.into_vec(),
    );
    if emits_packages {
        super::package::package_stage(input, target, &mut out);
    }
    out
}

pub(crate) fn root_name_findings(input: &CompileInput<'_>, target: &dyn Target) -> Vec<Diagnostic> {
    let local = input
        .project
        .units()
        .into_iter()
        .filter_map(|unit| {
            let plugin = unit
                .plugin
                .filter(|p| input.filter.includes(Some(&p.name)))?;
            Some(
                plugin
                    .root_files
                    .files
                    .diagnostics(unit, &plugin.dir, Some(target.id())),
            )
        })
        .flatten();
    local
        .chain(shared_name_findings(input.project, Some(target.id())))
        .collect()
}

pub(crate) fn shared_name_findings(
    project: &Project,
    host: Option<&'static str>,
) -> impl Iterator<Item = Diagnostic> {
    project
        .collection
        .iter()
        .flat_map(|collection| &collection.shared_resources)
        .flat_map(move |resource| resource.diagnostics(&project.root, host))
}

/// Parameter failure can stop compilation before any later unit is reached.
/// Only selected skills and contributors to this host's merged output are in scope.
fn failed_host_companion_names(
    input: &CompileInput<'_>,
    host: &HostCapabilities,
) -> Vec<Diagnostic> {
    let mut names = Vec::new();
    for unit in input.project.units() {
        let included = input.filter.includes(unit.plugin_name());
        for skill in unit.skills() {
            let resolved = resolve(skill, host, Scope::for_unit(unit));
            let merged = unit_supports_host(unit, host.id)
                && skill.frontmatter.targets.supports(host.id)
                && resolved.writes_file()
                && resolved.layout.merge;
            if !included && !merged {
                continue;
            }
            let Some(root) = companions::directory_root(unit, skill) else {
                continue;
            };
            match input.sources().companions(skill, unit, false) {
                Ok(discovered) => {
                    names.extend(discovered.variants.diagnostics(unit, root, Some(host.id)));
                },
                Err(error) => {
                    if included {
                        names.push(companion_discovery_error(
                            &error,
                            skill,
                            &input.project.root,
                            &resolved,
                        ));
                    }
                },
            }
        }
    }
    names
}

/// The override findings `target` retains for its selected artifacts, without rendering, for a
/// project-level failure that stops before compile (ADR-0030 D6, ADR-0039 D7).
pub(crate) fn selection_findings(
    input: &CompileInput<'_>,
    target: &dyn Target,
    flat_params_failed: bool,
) -> (Vec<Diagnostic>, Vec<miette::Report>) {
    let mut diags = Vec::new();
    let selected = input.selected_project(target.capabilities(), &mut diags);
    let scoped = selected.as_ref().map(|project| input.for_project(project));
    let input = scoped.as_ref().unwrap_or(input);
    let (mut selection, findings) = preselect_units(input, target, (false, false));
    diags.extend(findings);
    diags.retain(|d| retains(input.filter, d));
    // A flat failure is already known even if no artifact needed parameters during selection.
    if flat_params_failed || selection.has_errors() {
        diags.extend(failed_host_companion_names(input, target.capabilities()));
    }
    (diags, selection.take_errors())
}

/// Preselect the host, then compile its units in order if the root file names allow it.
fn compile_units(
    input: &CompileInput<'_>,
    target: &dyn Target,
    acc: &mut TargetAcc,
    named: bool,
) -> Result<(), CompileFailure> {
    // Selection is independent of plugin-root files, so their name errors keep its findings.
    acc.preselect(input, target, acc.mode != CompileMode::Lint);
    let params_failed = acc.selection.has_errors();
    let compiled = if named {
        // Skipped units would have raised their parameter errors lazily (ADR-0030 D6).
        acc.selection.pop_first_error().map_or(Ok(()), Err)
    } else {
        input
            .project
            .units()
            .into_iter()
            .enumerate()
            .try_for_each(|unit| compile_unit(input, unit, target, acc))
    };
    compiled.map_err(|error| {
        let mut failure = acc.failure(input.filter, error);
        if params_failed {
            failure
                .diags
                .extend(failed_host_companion_names(input, target.capabilities()));
        }
        failure
    })
}

/// Compile one unit's artifacts for `target`: skip narrowed plugin hosts (warning `WLP012` on
/// `--target`), plan asset copies for every `writes_file()` skill (including excluded plugins for
/// the gate), skip non-merged artifacts of excluded plugins without rendering, and resolve
/// parameters lazily only when the unit renders at least one artifact on this host.
fn compile_unit(
    input: &CompileInput<'_>,
    (index, unit): (usize, Unit<'_>),
    target: &dyn Target,
    acc: &mut TargetAcc,
) -> miette::Result<()> {
    // Lint and tokens preserve independent units when one unit cannot render.
    if matches!(acc.mode, CompileMode::Tokens | CompileMode::Lint)
        && acc.selection.take_error(index).is_some()
    {
        return Ok(());
    }
    let host = target.capabilities();
    let params = acc.selection.take_params(index);
    let render = params.as_ref().map(|params| {
        let roles = RoleLookup::new(unit, host, params, input.overrides);
        UnitRender {
            unit,
            ctx: roles.ctx_with_sources(input.sources()),
        }
    });
    let result = compile_unit_artifacts(input, (index, unit), target, acc, render.as_ref())
        .and_then(|reserves_package| {
            if let Some(error) = acc.selection.take_error(index) {
                return Err(error);
            }
            let Some(name) = unit.plugin_name() else {
                return Ok(());
            };
            if input.filter.includes(Some(name)) {
                if acc.emissions.has_package(name) {
                    acc.plan_plugin_files(unit, host, render.as_ref(), true)?;
                    acc.publish_roles(
                        (index, unit),
                        target,
                        render.as_ref().expect("package was rendered"),
                    )?;
                }
            } else if reserves_package {
                acc.plan_plugin_files(unit, host, None, false)?;
                reserve_roles(&mut acc.emissions, unit, host)?;
            }
            Ok(())
        });
    if let Some(render) = render {
        acc.diags.extend(render.roles().take_warnings());
        acc.collect_role_findings(unit, host, render.roles());
    }
    result
}

fn compile_unit_artifacts(
    input: &CompileInput<'_>,
    (index, unit): (usize, Unit<'_>),
    target: &dyn Target,
    acc: &mut TargetAcc,
    render: Option<&UnitRender<'_>>,
) -> miette::Result<bool> {
    let host = target.capabilities();
    let sources = input.sources();
    let plugin = unit.plugin_name();
    let included = input.filter.includes(plugin);
    let host_enabled = unit_supports_host(unit, host.id);
    if let Some(plugin) = plugin.filter(|_| !host_enabled && input.explicit_target) {
        acc.diags.push(target_skipped(plugin, host.id));
    }
    let mut unit_assets = (host_enabled && host.supports_assets && acc.mode != CompileMode::Zip)
        .then(|| fs::list_assets(unit.source_dir()))
        .transpose()?;
    let mut reserves_package = false;
    for (position, artifact) in unit.artifacts().iter().enumerate() {
        let resolved = resolve(artifact, host, Scope::for_unit(unit));
        if resolved.is_reference_file() {
            continue;
        }
        let supported = host_enabled && artifact.frontmatter.targets.supports(target.id());
        if supported {
            reserves_package |=
                matches!(resolved.placement, Placement::Package | Placement::Inline);
            acc.record_artifact(unit, artifact, &resolved, (host, &mut unit_assets))?;
        }
        if !supported || !should_render(&resolved, included, plugin.is_some()) {
            if included && !acc.selection.has_errors() {
                acc.prepare_companions(unit, artifact, &resolved, (sources, Validate))?;
            } else if !included && supported && resolved.writes_file() {
                acc.reserve_artifact(unit, artifact, &resolved, sources)?;
            }
            continue;
        }
        // Selection, rendering and a hook package's root files all use the unit's parameters.
        let render = render.ok_or_else(|| {
            acc.selection
                .take_error(index)
                .expect("unit was preselected")
        })?;
        let Some(view) = acc.selection.take_view(index, position) else {
            acc.validate_rejected_artifact_companions(unit, artifact, &resolved, sources);
            continue;
        };
        if !acc.accept_artifact(target, (unit, artifact), &view, resolved.plugin)? {
            if acc.mode == CompileMode::Tokens {
                acc.validate_rejected_artifact_companions(unit, artifact, &resolved, sources);
            }
            continue;
        }
        if artifact.kind == ArtifactKind::Hook {
            acc.publish_hooks(artifact, &resolved, unit, target)?;
            continue;
        }
        acc.render_with_companions((artifact, &view), &resolved, render, (input, target))?;
    }
    Ok(reserves_package)
}

fn should_render(resolved: &Resolved<'_>, included: bool, in_plugin: bool) -> bool {
    match resolved.placement {
        Placement::Inline => included && in_plugin,
        Placement::Package | Placement::Project => included || resolved.layout.merge,
        Placement::Drop | Placement::Pending => false,
    }
}

/// Selection per unit and the findings it raises, before any render can stop the host.
fn preselect_units(
    input: &CompileInput<'_>,
    target: &dyn Target,
    (linting, report_drops): (bool, bool),
) -> (Selection, Vec<Diagnostic>) {
    let host = target.capabilities();
    let mut selection = Selection::default();
    let mut diags = Vec::new();
    for (index, unit) in input.project.units().into_iter().enumerate() {
        let plugin = unit.plugin_name();
        let included = input.filter.includes(plugin);
        if !unit_supports_host(unit, host.id) {
            continue;
        }
        let mut params = None;
        for (position, artifact) in unit.artifacts().iter().enumerate() {
            if !artifact.frontmatter.targets.supports(host.id) {
                continue;
            }
            let resolved = resolve(artifact, host, Scope::for_unit(unit));
            if report_drops && included && resolved.placement == Placement::Drop {
                diags.push(drop_warning(artifact, host.id).with_plugin(plugin));
            }
            if !should_render(&resolved, included, plugin.is_some()) {
                continue;
            }
            let params = params.get_or_insert_with(|| match &input.flat_params {
                Some(values) => SelectionParams {
                    values: values.clone(),
                    unresolved: Default::default(),
                    error: None,
                },
                None => params::resolve_for_selection(
                    &unit.info().parameters,
                    &input.selection_overrides(linting, included),
                ),
            });
            let (view, findings) = admit_overrides(target, (unit, artifact), &resolved, params);
            diags.extend(findings);
            if let Some(view) = view {
                selection.insert_view(index, position, view);
            }
        }
        if let Some(params) = params {
            let resolved = match params.error {
                Some(error) => Err(error.into()),
                None => Ok(params.values),
            };
            selection.insert_params(index, resolved);
        }
    }
    (selection, diags)
}

fn record_token_root_names(
    tokens: &mut TokenState,
    diags: &mut Vec<Diagnostic>,
    (unit, plugin, host): (Unit<'_>, &weaft_core::ir::Plugin, &'static str),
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

/// The field findings of a reached role, plus its required fields when core lint skipped it.
fn reached_role_findings(
    beneficiary: Unit<'_>,
    role: RoleIdentity<'_>,
    host: &HostCapabilities,
    lint: &LintState<'_>,
) -> Vec<Diagnostic> {
    let (unit, artifact) = role_source(beneficiary.project, role);
    let mut findings = weaft_core::lint::reached_role_field_findings(unit, artifact, host);
    // Core lint already checks required fields on selected sources.
    if lint.is_unselected(unit.plugin_name()) {
        let mut required = Vec::new();
        weaft_core::lint::required::check_prose(artifact, &mut required);
        findings.extend(required.into_iter().map(|d| {
            d.with_host(host.id)
                .with_plugin(unit.plugin_name())
                .with_project_source(&artifact.source_path, &unit.project.root)
        }));
    }
    findings
}

fn reserve_roles(
    emissions: &mut Emissions,
    unit: Unit<'_>,
    host: &'static HostCapabilities,
) -> miette::Result<()> {
    if !host.has_reference_roles() {
        return Ok(());
    }
    let params = ParamValues::new();
    let lookup = RoleLookup::new(unit, host, &params, &[]);
    let mut reserved = BTreeSet::new();
    for role in lookup.claims() {
        let (_, artifact) = role_source(unit.project, role);
        let resolved = resolve(artifact, host, Scope::for_unit(unit));
        let path = output_path(&resolved, role.name);
        // Several unreached sources can supply the same package reference file.
        if !reserved.insert(PathBuf::from(normalize_separators(&path))) {
            continue;
        }
        emissions.push_unrendered(Unrendered {
            plugin: unit.plugin_name().map(str::to_owned),
            path,
            source: Some(source_entry(artifact, &unit.project.root)?),
        });
    }
    Ok(())
}

fn unrepresented_role_findings(
    emissions: &Emissions,
    input: &CompileInput<'_>,
    host: &HostCapabilities,
) -> Vec<Diagnostic> {
    let mut findings = Vec::new();
    if !host.has_reference_roles() {
        return findings;
    }
    for unit in input.project.units() {
        if !input.filter.includes(unit.plugin_name()) || !unit_supports_host(unit, host.id) {
            continue;
        }
        if unit
            .plugin_name()
            .is_some_and(|name| emissions.has_package_files(name))
        {
            continue;
        }
        for role in unit.agents().filter(|role| {
            resolve(role, host, Scope::for_unit(unit)).is_reference_file()
                && role.frontmatter.targets.supports(host.id)
                && !emissions.role_emitted(&role.source_path)
        }) {
            let path = role
                .source_path
                .strip_prefix(&unit.project.root)
                .expect("authored role is in the project");
            let name = &role.frontmatter.name;
            findings.push(
                Diagnostic::warning(
                    &rules::WLC001,
                    format!(
                        "subagent `{name}` from `{}` has no eligible beneficiary on `{}`",
                        filesystem_member_path(path),
                        host.id
                    ),
                )
                .with_host(host.id)
                .with_artifact(ArtifactKind::Subagent, name)
                .with_plugin(unit.plugin_name()),
            );
        }
    }
    findings
}

fn validate_zip_layout_name(
    zip: bool,
    artifact: &Artifact,
    resolved: &Resolved<'_>,
) -> miette::Result<()> {
    let name = &artifact.frontmatter.name;
    // Check the substitution for separators. The inventory checks the composed components.
    if zip
        && resolved.writes_file()
        && resolved.layout.path_template.contains("{name}")
        && name.contains(['/', '\\'])
    {
        bail!(
            "invalid ZIP layout name {name:?} in {}",
            artifact.source_path.display()
        );
    }
    Ok(())
}

type PackageFileCandidate<'a> = (
    Cow<'a, Path>,
    Option<&'a fs::CompanionFile>,
    Option<&'a Path>,
);

fn package_file_candidates<'a>(
    unit: Unit<'a>,
    host: &'static str,
) -> impl Iterator<Item = PackageFileCandidate<'a>> {
    let local = unit
        .plugin
        .into_iter()
        .flat_map(move |plugin| {
            let files = &plugin.root_files;
            files.files.select(host).chain(
                files
                    .readme
                    .iter()
                    .map(|file| (Path::new("README.md"), Some(file))),
            )
        })
        .map(|(logical, file)| (Cow::Borrowed(logical), file, None));
    let shared = unit.shared_resources().flat_map(move |resource| {
        resource.files.select(host).map(|(logical, file)| {
            let logical = Path::new(weaft_core::shared_resources::DESTINATION).join(logical);
            (Cow::Owned(logical), file, Some(resource.root.as_path()))
        })
    });
    local.chain(shared)
}

impl TargetAcc<'_> {
    fn publish_roles(
        &mut self,
        (index, unit): (usize, Unit<'_>),
        target: &dyn Target,
        render: &UnitRender<'_>,
    ) -> miette::Result<()> {
        let host = target.capabilities();
        if !host.has_reference_roles() {
            return Ok(());
        }
        let mut own_outputs = BTreeSet::new();
        for (position, artifact) in unit.artifacts().iter().enumerate() {
            let resolved = resolve(artifact, host, Scope::for_unit(unit));
            if !resolved.is_reference_file() || !artifact.frontmatter.targets.supports(host.id) {
                continue;
            }
            let Some(view) = self.selection.take_view(index, position) else {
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
            validate_zip_layout_name(self.mode == CompileMode::Zip, artifact, &resolved)?;
            if matches!(
                self.render_artifact((artifact, &view), &resolved, render, target)?,
                CompanionPlan::Select(_)
            ) {
                own_outputs.insert(artifact.source_path.as_path());
                self.emissions
                    .mark_role_emitted(artifact.source_path.clone());
            }
        }
        for role in render.roles().reached() {
            if own_outputs.contains(role.identity.source_path) {
                continue;
            }
            let (_, artifact) = role_source(unit.project, role.identity);
            let resolved = resolve(
                artifact,
                host,
                Scope::Package {
                    plugin: role.beneficiary,
                },
            );
            validate_zip_layout_name(self.mode == CompileMode::Zip, artifact, &resolved)?;
            let framed = target.frame_artifact(&resolved, Default::default(), &role.body);
            let file = target.emit_artifact(&resolved, role.identity.name, framed);
            self.emissions.push_emitted(
                &resolved,
                file,
                source_entry(artifact, &unit.project.root)?,
            );
            self.emissions
                .mark_role_emitted(artifact.source_path.clone());
        }
        Ok(())
    }

    fn collect_role_findings(
        &mut self,
        beneficiary: Unit<'_>,
        host: &HostCapabilities,
        lookup: &RoleLookup<'_>,
    ) {
        self.role_findings
            .record_new(dependency_role_findings(lookup));
        let Some(name) = beneficiary.plugin_name() else {
            return;
        };
        let reached = || {
            lookup
                .attempted()
                .into_iter()
                .filter(|role| role.owner != Some(name))
        };
        if let Some(tokens) = &mut self.tokens {
            if reached().next().is_some() {
                tokens.mark_relevant(name);
            }
        }
        if let Some(lint) = &mut self.lint {
            for role in reached() {
                if lint.first_check(name, role.source_path) {
                    let findings = reached_role_findings(beneficiary, role, host, lint);
                    self.role_findings
                        .extend(findings.into_iter().map(|d| for_beneficiary(d, Some(name))));
                }
            }
        }
    }

    fn record_artifact(
        &mut self,
        unit: Unit<'_>,
        artifact: &Artifact,
        resolved: &Resolved<'_>,
        (host, unit_assets): (&HostCapabilities, &mut Option<Vec<fs::Asset>>),
    ) -> miette::Result<()> {
        validate_zip_layout_name(self.mode == CompileMode::Zip, artifact, resolved)?;
        self.emissions.push_entry(GateEntry {
            plugin: unit.plugin_name().map(str::to_owned),
            kind: artifact.kind,
            name: artifact.frontmatter.name.clone(),
            placement: resolved.placement,
        });
        if host.supports_assets && artifact.kind == ArtifactKind::Skill && resolved.writes_file() {
            let assets = match &*unit_assets {
                Some(assets) => assets,
                None => unit_assets.insert(fs::list_assets_strict(unit.source_dir())?),
            };
            self.emissions.push_assets(skill_asset_copies(
                resolved,
                artifact,
                assets,
                &unit.project.root,
            ));
        }
        if let Some(diag) = placement_warning(unit, artifact, host, resolved)? {
            self.diags.push(diag);
        }
        Ok(())
    }

    fn reserve_artifact(
        &mut self,
        unit: Unit<'_>,
        artifact: &Artifact,
        resolved: &Resolved<'_>,
        sources: &SourceDiscovery,
    ) -> miette::Result<()> {
        self.emissions.push_unrendered(Unrendered {
            plugin: resolved.plugin.map(str::to_owned),
            path: output_path(resolved, &artifact.frontmatter.name),
            source: Some(source_entry(artifact, &unit.project.root)?),
        });
        if let Some(prepared) =
            self.prepare_companions(unit, artifact, resolved, (sources, Reserve))?
        {
            self.plan_companions(artifact, resolved, (CompanionPlan::Reserve, 0), &prepared)?;
        }
        Ok(())
    }

    /// The failure for `error`, keeping the findings retained so far.
    fn failure(&mut self, filter: &PluginFilter, error: miette::Report) -> CompileFailure {
        discard_hook_route_notices(&mut self.diags);
        let diags = std::mem::take(&mut self.diags)
            .into_iter()
            .filter(|d| retains(filter, d))
            .chain(self.role_findings.take())
            .collect();
        let param_errors = self.selection.take_errors();
        CompileFailure {
            diags,
            error,
            param_errors,
        }
    }

    /// Retain selected drop and override findings before an independent failure can stop the host.
    fn preselect(&mut self, input: &CompileInput<'_>, target: &dyn Target, report_drops: bool) {
        let linting = self.mode == CompileMode::Lint;
        let (selection, findings) = preselect_units(input, target, (linting, report_drops));
        self.selection = selection;
        self.diags.extend(findings);
    }

    fn accept_artifact(
        &mut self,
        target: &dyn Target,
        (unit, artifact): (Unit<'_>, &Artifact),
        view: &OverrideView,
        plugin: Option<&str>,
    ) -> Result<bool, WeftError> {
        match target.validate_artifact(artifact, view) {
            Ok(()) => Ok(true),
            Err(error) if self.mode.collects_render_errors() => {
                self.diags.push(restriction_finding(
                    error,
                    artifact,
                    plugin,
                    &unit.project.root,
                )?);
                Ok(false)
            },
            Err(error) => Err(error),
        }
    }

    fn render_artifact_body(
        &mut self,
        artifact: &Artifact,
        resolved: &Resolved<'_>,
        render: &UnitRender<'_>,
    ) -> Result<Option<String>, WeftError> {
        match render::render_scoped(artifact, &render.ctx) {
            Ok(body) => Ok(Some(body)),
            Err(error) if retain_dependency_parameter_error(self.tokens.as_mut(), &error) => {
                Ok(None)
            },
            Err(error @ WeftError::Render { host, .. }) => {
                let diagnose =
                    self.mode.collects_render_errors() || render::is_raw_variant_include(&error);
                let relevant = self.mode != CompileMode::Tokens
                    || resolved.is_reference_file()
                    || (resolved.plugin.is_some() && is_blocked_include(&error))
                    || !render.roles().last_requests().is_empty();
                if relevant && (diagnose || nested_render_error(&error).is_some()) {
                    let finding = if self.mode == CompileMode::Tokens && resolved.plugin.is_some() {
                        artifact_token_render_error(
                            &error,
                            artifact,
                            resolved,
                            render.ctx.project_root,
                        )
                    } else {
                        Diagnostic::error(render_rule(&error), artifact_render_message(&error))
                            .with_artifact(artifact.kind, &artifact.frontmatter.name)
                            .with_host(host)
                            .with_plugin(resolved.plugin)
                    };
                    self.diags.push(
                        finding.with_help("check `host.*` references and `{% include %}` paths"),
                    );
                }
                if diagnose { Ok(None) } else { Err(error) }
            },
            Err(error @ WeftError::Read { .. }) if self.mode == CompileMode::Tokens => {
                if resolved.is_reference_file() {
                    self.diags.push(artifact_token_render_error(
                        &error,
                        artifact,
                        resolved,
                        render.ctx.project_root,
                    ));
                }
                Ok(None)
            },
            Err(error) => Err(error),
        }
    }

    fn render_artifact<'a, 'ctx>(
        &mut self,
        (artifact, view): (&Artifact, &OverrideView),
        resolved: &Resolved<'_>,
        render: &'a UnitRender<'ctx>,
        target: &dyn Target,
    ) -> miette::Result<CompanionPlan<'a, 'ctx>> {
        let Some(body) = self.render_artifact_body(artifact, resolved, render)? else {
            return Ok(CompanionPlan::Diagnose(render));
        };
        let mut mapped = map_fields(resolved, artifact, view, target.field_transforms());
        if let Some(profile) =
            weaft_core::profiles::resolve(artifact, render.ctx.project, render.ctx.host, view)
                .map_err(|e| miette::miette!("{e}"))?
        {
            profile.apply(&mut mapped, render.ctx.host);
        }
        if resolved.placement == Placement::Inline {
            if let Some(plugin) = resolved.plugin {
                self.emissions.push_inline(
                    plugin,
                    InlineArtifact {
                        kind: artifact.kind,
                        name: artifact.frontmatter.name.clone(),
                        description: artifact.frontmatter.description.clone(),
                        body,
                        fields: mapped,
                    },
                );
            }
            return Ok(CompanionPlan::Select(render));
        }

        let framed = target.frame_artifact(resolved, mapped, &body);
        let file = target.emit_artifact(resolved, &artifact.frontmatter.name, framed);
        self.emissions.push_emitted(
            resolved,
            file,
            source_entry(artifact, render.ctx.project_root)?,
        );
        Ok(CompanionPlan::Select(render))
    }

    /// Translate a Hook artifact for this host; only a non-empty result emits a file.
    fn publish_hooks(
        &mut self,
        artifact: &Artifact,
        resolved: &Resolved<'_>,
        unit: Unit<'_>,
        target: &dyn Target,
    ) -> miette::Result<()> {
        let source = source_entry(artifact, &unit.project.root)?;
        let published = super::hook_publish::publish(
            artifact,
            target.capabilities(),
            resolved.plugin,
            &source.source_path,
        )?;
        if let Some(tokens) = &mut self.tokens {
            tokens.extend_hook_errors(
                published
                    .diags
                    .into_iter()
                    .filter(|d| d.rule() == &rules::WLH006 && d.is_error()),
            );
        } else {
            self.diags.extend(published.diags);
        }
        if let Some(output) = published.output {
            if output.needs_adapter() {
                self.plan_adapter(
                    unit,
                    resolved.host_id,
                    output.adapter_scripts(),
                    source.clone(),
                )?;
            }
            let json = output.to_json();
            let file = target.emit_artifact(resolved, &artifact.frontmatter.name, json);
            self.emissions.push_emitted(resolved, file, source);
        }
        Ok(())
    }

    fn plan_adapter(
        &mut self,
        unit: Unit<'_>,
        host: &'static str,
        scripts: &[String],
        source: SourceEntry,
    ) -> miette::Result<()> {
        let plugin = unit.plugin.expect("adapted hooks require a plugin");
        let adapter = Path::new("scripts/weaft-adapter.py");
        let members: BTreeSet<_> = plugin
            .root_files
            .files
            .select(host)
            .filter_map(|(path, file)| file.map(|_| path))
            .collect();
        if members.contains(adapter) {
            miette::bail!(
                "{}: {} is reserved for adapted hooks",
                plugin.name,
                adapter.display()
            );
        }
        for script in scripts {
            if !members.contains(Path::new(script)) {
                miette::bail!("{}: missing {host} hook script {script}", plugin.name);
            }
        }
        self.emissions.push_companion(Companion {
            path: package_root(&plugin.name).join(adapter),
            plugin: Some(plugin.name.clone()),
            source,
            bytes: (self.mode != CompileMode::Tokens)
                .then(|| weaft_targets::portable_hooks::COMMAND_ADAPTER.to_vec()),
            mode: file_mode(adapter),
            budget: None,
            icon: false,
            origin: FileOrigin::Local,
            reserved: false,
        });
        Ok(())
    }

    fn render_with_companions(
        &mut self,
        (artifact, view): (&Artifact, &OverrideView),
        resolved: &Resolved<'_>,
        render: &UnitRender<'_>,
        (input, target): (&CompileInput<'_>, &dyn Target),
    ) -> miette::Result<()> {
        if self.mode == CompileMode::Tokens
            && render.unit.plugin.is_some()
            && companions::directory_root(render.unit, artifact).is_some()
        {
            return self.probe_token_skill((artifact, view), resolved, render, (input, target));
        }
        // Give a reached include's render error precedence over a companion walk error.
        let unit = render.unit;
        let prepared = self.prepare_companions(unit, artifact, resolved, (input.sources(), Render));
        let malformed = matches!(&prepared, Ok(Some(p)) if !p.variants.errors.is_empty());
        if input.filter.includes(unit.plugin_name()) && malformed {
            return Ok(());
        }
        let plan = self.render_artifact((artifact, view), resolved, render, target)?;
        let copied = self.take_copied_companions(artifact, resolved, &render.ctx);
        if let Some(prepared) = prepared? {
            self.plan_companions(artifact, resolved, (plan, copied), &prepared)?;
        }
        Ok(())
    }

    fn probe_token_skill(
        &mut self,
        (owner, view): (&Artifact, &OverrideView),
        resolved: &Resolved<'_>,
        render: &UnitRender<'_>,
        (input, target): (&CompileInput<'_>, &dyn Target),
    ) -> miette::Result<()> {
        let unit = render.unit;
        let host = render.ctx.host;
        let root = companions::directory_root(unit, owner).expect("directory skill");
        let probe = input.sources().token_companion_probe(owner, unit);
        let prepared = PreparedCompanions {
            skill_dir: companion_skill_dir(unit, resolved, &owner.frontmatter.name),
            variants: probe.discovery.variants,
        };
        let malformed = !prepared.variants.errors.is_empty();
        self.diags
            .extend(prepared.variants.diagnostics(unit, root, Some(host.id)));

        let incomplete = malformed || !probe.errors.is_empty();
        let site = render.site(malformed);
        let scoped = UnitRender {
            unit,
            ctx: site.lookup().ctx_with_sources(&probe.sources),
        };
        let plan = if malformed {
            self.render_artifact_body(owner, resolved, &scoped)?;
            CompanionPlan::Diagnose(&scoped)
        } else {
            self.render_artifact((owner, view), resolved, &scoped, target)?
        };
        let plan = if incomplete {
            CompanionPlan::Diagnose(&scoped)
        } else {
            plan
        };
        let copied = self.take_copied_companions(owner, resolved, &scoped.ctx);
        let companion_requested =
            self.plan_companions(owner, resolved, (plan, copied), &prepared)?;
        self.collect_role_findings(unit, host, scoped.roles());
        if companion_requested {
            self.diags.extend(probe.errors.iter().map(|error| {
                companion_discovery_error(error, owner, &unit.project.root, resolved)
            }));
        }
        Ok(())
    }

    fn validate_rejected_artifact_companions(
        &mut self,
        unit: Unit<'_>,
        owner: &Artifact,
        resolved: &Resolved<'_>,
        sources: &SourceDiscovery,
    ) {
        if self.mode == CompileMode::Tokens {
            if resolved.placement == Placement::Package {
                if let Some(root) = companions::directory_root(unit, owner) {
                    let probe = sources.token_companion_probe(owner, unit);
                    self.diags.extend(probe.discovery.variants.diagnostics(
                        unit,
                        root,
                        Some(resolved.host_id),
                    ));
                }
            }
            return;
        }
        // The host-wide scan owns discovery diagnostics after parameter failure.
        if self.selection.has_errors() {
            return;
        }
        if let Err(error) = self.prepare_companions(unit, owner, resolved, (sources, Validate)) {
            self.diags.push(companion_discovery_error(
                &error,
                owner,
                &unit.project.root,
                resolved,
            ));
        }
    }

    fn prepare_companions(
        &mut self,
        unit: Unit<'_>,
        owner: &Artifact,
        resolved: &Resolved<'_>,
        (sources, preparation): (&SourceDiscovery, CompanionPreparation),
    ) -> Result<Option<PreparedCompanions>, WeftError> {
        let Some(root) = companions::directory_root(unit, owner) else {
            return Ok(None);
        };
        let skill_dir = (preparation != Validate)
            .then(|| companion_skill_dir(unit, resolved, &owner.frontmatter.name))
            .flatten();
        if preparation == Reserve && skill_dir.is_none() {
            return Ok(None);
        }
        let discovery = sources.companions(owner, unit, preparation != Reserve);
        let discovered = match discovery {
            Ok(discovered) => discovered,
            Err(error) if self.mode == CompileMode::Lint => {
                self.diags.push(companion_discovery_error(
                    &error,
                    owner,
                    &unit.project.root,
                    resolved,
                ));
                if let Some(directory) = skill_dir.filter(|_| preparation == Render) {
                    self.emissions
                        .mark_companion_root_incomplete(filesystem_member_path(&directory));
                }
                return Ok(None);
            },
            Err(_) if self.mode == CompileMode::Tokens && preparation != Render => return Ok(None),
            Err(error) => return Err(error),
        };
        let variants = discovered.variants;
        // Tokens evaluates preparation at the owning skill, even if another unit failed selection.
        if self.mode != CompileMode::Tokens
            && preparation != Reserve
            && !self.selection.has_errors()
        {
            self.diags
                .extend(variants.diagnostics(unit, root, Some(resolved.host_id)));
        }
        if preparation == Render {
            for finding in discovered.findings {
                self.diags.push(companion_warning(
                    finding,
                    &owner.frontmatter.name,
                    resolved.host_id,
                    resolved.plugin,
                ));
            }
        }
        Ok(Some(PreparedCompanions {
            skill_dir,
            variants,
        }))
    }

    /// Report what copying a companion found, and count the copies that weren't skipped.
    fn take_copied_companions(
        &mut self,
        owner: &Artifact,
        resolved: &Resolved<'_>,
        ctx: &RenderCtx<'_>,
    ) -> usize {
        let copied = ctx.take_copied_companions(owner);
        let count = copied.len();
        for finding in copied.into_iter().flatten() {
            self.diags.push(companion_warning(
                finding,
                &owner.frontmatter.name,
                resolved.host_id,
                resolved.plugin,
            ));
        }
        count
    }

    fn plan_companions(
        &mut self,
        owner: &Artifact,
        resolved: &Resolved<'_>,
        (plan, copied): (CompanionPlan<'_, '_>, usize),
        prepared: &PreparedCompanions,
    ) -> miette::Result<bool> {
        let host = resolved.host_id;
        let name = &owner.frontmatter.name;
        let plugin = resolved.plugin;
        let Some(skill_dir) = &prepared.skill_dir else {
            let count = prepared
                .variants
                .select(host)
                .filter(|(_, source)| source.is_some())
                .count()
                .saturating_sub(copied);
            if count > 0 && matches!(plan, CompanionPlan::Select(_)) {
                self.diags.push(
                    Diagnostic::warning(
                        &rules::WLC015,
                        format!("skill `{name}`: host `{host}` skipped {count} companion file(s)"),
                    )
                    .with_artifact(ArtifactKind::Skill, name)
                    .with_host(host)
                    .with_plugin(plugin),
                );
            }
            return Ok(false);
        };
        let mut requested = false;
        for (relative, candidate) in prepared.variants.select(host) {
            if let Some(candidate) = candidate {
                requested |= self.plan_companion(
                    owner,
                    resolved,
                    plan,
                    (candidate, relative, skill_dir.join(relative)),
                )?;
            } else if matches!(plan, CompanionPlan::Select(_)) {
                self.diags.push(diags::missing_variant(
                    host,
                    plugin,
                    &skill_dir.join(relative),
                ));
            }
        }
        Ok(requested)
    }

    fn plan_plugin_files(
        &mut self,
        unit: Unit<'_>,
        host: &'static HostCapabilities,
        render: Option<&UnitRender<'_>>,
        included: bool,
    ) -> miette::Result<()> {
        let (Some(spec), Some(plugin)) = (host.package, unit.plugin) else {
            return Ok(());
        };
        let name = plugin.name.as_str();
        let root = package_root(name);
        let mut skipped = Vec::new();
        let mut incidental_errors = Vec::new();
        for (logical, source, shared_root) in package_file_candidates(unit, host.id) {
            let logical = logical.as_ref();
            if let Some(source) = source {
                if spec.plugin_files {
                    self.plan_plugin_file(
                        unit,
                        render,
                        (
                            source,
                            &root.join(files::destination(logical)),
                            logical,
                            shared_root,
                        ),
                        &mut incidental_errors,
                    )?;
                } else if included {
                    let source_base = if shared_root.is_some() {
                        &unit.project.root
                    } else {
                        &plugin.dir
                    };
                    skipped.push(
                        source
                            .authored
                            .strip_prefix(source_base)
                            .unwrap_or(&source.authored),
                    );
                }
            } else if included && spec.plugin_files {
                self.diags
                    .push(diags::missing_variant(host.id, Some(name), logical));
            }
        }
        let skipped_icon = self.plan_plugin_icon(
            unit,
            render,
            (&root, spec.icon_path),
            &mut incidental_errors,
        )?;
        if included {
            skipped.extend(skipped_icon);
        }
        if self.is_token_relevant(name) || render.is_some_and(|r| r.attempted_dependency(name)) {
            self.diags.extend(incidental_errors);
        }
        if !skipped.is_empty() {
            self.diags
                .push(diags::plugin_files_skipped(host.id, name, skipped));
        }
        Ok(())
    }

    fn plan_plugin_icon<'a>(
        &mut self,
        unit: Unit<'a>,
        render: Option<&UnitRender<'_>>,
        (root, template): (&Path, Option<&str>),
        incidental_errors: &mut Vec<Diagnostic>,
    ) -> miette::Result<Option<&'a Path>> {
        let Some(plugin) = unit.plugin else {
            return Ok(None);
        };
        let Some(icon) = &plugin.root_files.icon else {
            return Ok(None);
        };
        let Some(template) = template else {
            return Ok(Some(
                icon.source
                    .authored
                    .strip_prefix(&plugin.dir)
                    .expect("plugin icon source"),
            ));
        };
        let logical = icon.destination(template);
        self.plan_plugin_file(
            unit,
            render,
            (&icon.source, &root.join(&logical), &logical, None),
            incidental_errors,
        )?;
        Ok(None)
    }

    fn plan_plugin_file(
        &mut self,
        unit: Unit<'_>,
        render: Option<&UnitRender<'_>>,
        (file, path, logical, shared_root): (&fs::CompanionFile, &Path, &Path, Option<&Path>),
        incidental_errors: &mut Vec<Diagnostic>,
    ) -> miette::Result<()> {
        let source = file
            .authored
            .strip_prefix(&unit.project.root)
            .expect("project source");
        let source_path = filesystem_member_path(source);
        let plugin = unit.plugin_name();
        let bytes = match render {
            Some(render) if files::renders_markdown(logical) => {
                let Some(bytes) = self.render_package_markdown(
                    render,
                    (file, shared_root),
                    (path, &source_path),
                    incidental_errors,
                )?
                else {
                    return Ok(());
                };
                Some(bytes)
            },
            Some(_) if self.mode != CompileMode::Tokens => Some(file.read_bytes()?),
            _ => None,
        };
        self.emissions.push_companion(Companion {
            path: path.to_path_buf(),
            plugin: plugin.map(str::to_owned),
            source: SourceEntry {
                artifact: unit
                    .plugin_name()
                    .expect("plugin root file owner")
                    .to_owned(),
                kind: "plugin-file".into(),
                source_path,
            },
            bytes,
            mode: file_mode(logical),
            budget: None,
            origin: if shared_root.is_some() {
                FileOrigin::Shared
            } else {
                FileOrigin::Local
            },
            reserved: render.is_none(),
            icon: unit
                .plugin
                .and_then(|plugin| plugin.root_files.icon.as_ref())
                .is_some_and(|icon| icon.source.authored == file.authored),
        });
        Ok(())
    }

    fn render_package_markdown(
        &mut self,
        render: &UnitRender<'_>,
        (file, shared_root): (&fs::CompanionFile, Option<&Path>),
        (path, source_path): (&Path, &str),
        incidental_errors: &mut Vec<Diagnostic>,
    ) -> miette::Result<Option<Vec<u8>>> {
        let ctx = &render.ctx;
        let plugin = render.unit.plugin_name();
        let result = match shared_root {
            Some(root) => render::render_shared_markdown_scoped(file, root, ctx),
            None => render::render_plugin_markdown_scoped(file, ctx),
        };
        let incidental = self.mode == CompileMode::Tokens
            && result.is_err()
            && render.roles().last_requests().is_empty()
            && !result.as_ref().is_err_and(required_companion_error);
        let previous_findings = self.diags.len();
        let rendered = self
            .handle_companion_render(result, true, (path, source_path), (ctx.host.id, plugin))
            .wrap_err_with(|| {
                if let Some(plugin) = plugin.filter(|_| shared_root.is_some()) {
                    format!(
                        "[{plugin}] {}: render error in `{source_path}`",
                        ctx.host.id
                    )
                } else {
                    format!("{}: render error in `{source_path}`", ctx.host.id)
                }
            })?;
        if incidental {
            incidental_errors.extend(self.diags.drain(previous_findings..));
        }
        Ok(rendered.map(|RenderedCompanion { bytes, findings }| {
            self.report_plugin_render_findings(findings, ctx, source_path);
            bytes
        }))
    }

    fn report_plugin_render_findings(
        &mut self,
        findings: Vec<CompanionFinding>,
        ctx: &RenderCtx<'_>,
        source_path: &str,
    ) {
        for finding in findings {
            if let CompanionFinding::EmptyRender { message, .. } = finding {
                self.diags.push(
                    Diagnostic::warning(&rules::WLT003, message)
                        .with_plugin(ctx.plugin.as_ref().map(|plugin| plugin.name))
                        .with_host(ctx.host.id)
                        .with_location(source_path),
                );
            }
        }
    }

    fn record_companion_path(
        &mut self,
        plan: CompanionPlan<'_, '_>,
        resolved: &Resolved<'_>,
        path: &Path,
    ) {
        if let (CompanionPlan::Select(_), Placement::Package, Some(plugin)) =
            (plan, resolved.placement, resolved.plugin)
        {
            self.emissions.add_package_path(plugin, path.to_path_buf());
        }
    }

    fn plan_companion(
        &mut self,
        owner: &Artifact,
        resolved: &Resolved<'_>,
        plan: CompanionPlan<'_, '_>,
        (candidate, logical, path): (&CompanionCandidate, &Path, PathBuf),
    ) -> miette::Result<bool> {
        let name = &owner.frontmatter.name;
        let plugin = resolved.plugin;
        let source_path = filesystem_member_path(&candidate.source_path);
        let tokens = self.mode == CompileMode::Tokens;
        let mut requested = false;
        let bytes =
            if tokens && matches!(plan, CompanionPlan::Select(_)) && !candidate.is_markdown() {
                None
            } else if let CompanionPlan::Select(render) | CompanionPlan::Diagnose(render) = plan {
                let diagnose_only = matches!(plan, CompanionPlan::Diagnose(_));
                if diagnose_only && !candidate.is_markdown() {
                    return Ok(false);
                }
                // Checking a failed skill's companion cannot commit its dependency copies.
                let site = render.site(diagnose_only);
                let result = render::render_companion_scoped(owner, candidate, &site);
                requested = tokens && !site.lookup().last_requests().is_empty();
                if diagnose_only {
                    self.collect_role_findings(render.unit, render.ctx.host, site.lookup());
                    if result.is_ok() {
                        return Ok(requested);
                    }
                }
                let relevant =
                    !tokens || requested || result.as_ref().is_err_and(required_companion_error);
                let Some(RenderedCompanion { bytes, findings }) = self.handle_companion_render(
                    result,
                    relevant,
                    (&path, &source_path),
                    (resolved.host_id, plugin),
                )?
                else {
                    return Ok(requested);
                };
                for finding in findings {
                    self.diags
                        .push(companion_warning(finding, name, resolved.host_id, plugin));
                }
                Some(bytes)
            } else {
                None
            };
        self.record_companion_path(plan, resolved, &path);
        self.emissions.push_companion(Companion {
            path,
            plugin: plugin.map(str::to_owned),
            source: SourceEntry {
                artifact: name.clone(),
                kind: "companion".to_owned(),
                source_path,
            },
            bytes,
            mode: file_mode(logical),
            budget: resolved.cell.budget,
            icon: false,
            origin: FileOrigin::Local,
            reserved: matches!(plan, CompanionPlan::Reserve),
        });
        Ok(requested)
    }

    fn handle_companion_render(
        &mut self,
        result: Result<CompanionRender, WeftError>,
        relevant: bool,
        (path, source_path): (&Path, &str),
        (host, plugin): (&'static str, Option<&str>),
    ) -> miette::Result<Option<RenderedCompanion>> {
        match result {
            Ok(CompanionRender::Emitted { bytes, findings }) => {
                Ok(Some(RenderedCompanion { bytes, findings }))
            },
            Ok(CompanionRender::Omitted { when }) => {
                self.emissions.push_omitted(SourceMapOmitted {
                    path: filesystem_member_path(path),
                    source_path: source_path.to_owned(),
                    when,
                });
                Ok(None)
            },
            Err(error) if retain_dependency_parameter_error(self.tokens.as_mut(), &error) => {
                Ok(None)
            },
            Err(error) => {
                let diagnose =
                    self.mode.collects_render_errors() || render::is_raw_variant_include(&error);
                if relevant && (diagnose || nested_render_error(&error).is_some()) {
                    self.diags
                        .push(companion_error(&error, host, source_path).with_plugin(plugin));
                }
                if diagnose {
                    Ok(None)
                } else {
                    Err(error.into())
                }
            },
        }
    }
}

pub(crate) fn companion_skill_dir(
    unit: Unit<'_>,
    resolved: &Resolved<'_>,
    name: &str,
) -> Option<PathBuf> {
    unit.info()
        .targets
        .host(resolved.host_id)
        .is_some_and(|host| resolved.ships_companions(host))
        .then(|| skill_asset_dir(resolved, name))
}

fn companion_warning(
    finding: CompanionFinding,
    name: &str,
    host: &'static str,
    plugin: Option<&str>,
) -> Diagnostic {
    let (rule, message) = match finding {
        CompanionFinding::DynamicInclude { message } => (&rules::WLT004, message),
        CompanionFinding::ConditionalInclude { message } => (&rules::WLT005, message),
        CompanionFinding::EmptyRender { message, .. } => (&rules::WLT003, message),
    };
    Diagnostic::warning(rule, message)
        .with_artifact(ArtifactKind::Skill, name)
        .with_host(host)
        .with_plugin(plugin)
}

fn role_source<'a>(project: &'a Project, role: RoleIdentity<'_>) -> (Unit<'a>, &'a Artifact) {
    let unit = project
        .units()
        .into_iter()
        .find(|unit| unit.plugin_name() == role.owner)
        .expect("role owner belongs to the project");
    let artifact = unit
        .agents()
        .find(|artifact| artifact.source_path == role.source_path)
        .expect("role comes from its owner's subagents");
    (unit, artifact)
}

pub(crate) fn artifact_token_render_error(
    error: &WeftError,
    artifact: &Artifact,
    resolved: &Resolved<'_>,
    root: &Path,
) -> Diagnostic {
    let path = artifact
        .source_path
        .strip_prefix(root)
        .expect("artifact source is in the project");
    companion_error(error, resolved.host_id, &filesystem_member_path(path))
        .with_plugin(resolved.plugin)
}

fn companion_discovery_error(
    error: &WeftError,
    owner: &Artifact,
    root: &Path,
    resolved: &Resolved<'_>,
) -> Diagnostic {
    let path = match error {
        WeftError::Read { path, .. } | WeftError::Frontmatter { path, .. } => path,
        _ => &owner.source_path,
    };
    let authored = filesystem_member_path(path.strip_prefix(root).unwrap_or(path));
    companion_error(error, resolved.host_id, &authored).with_plugin(resolved.plugin)
}

fn render_rule(error: &WeftError) -> &'static Rule {
    if render::is_raw_variant_include(error) {
        &rules::WLP019
    } else {
        &rules::WLT001
    }
}

fn required_companion_error(error: &WeftError) -> bool {
    is_blocked_include(error) || render::is_operation_failure(error)
}

fn is_blocked_include(error: &WeftError) -> bool {
    render::is_raw_variant_include(error) || companions::is_rejected_companion_include(error)
}

fn companion_error(error: &WeftError, host: &'static str, path: &str) -> Diagnostic {
    if let WeftError::Render { source, .. } = error {
        let rule = render_rule(error);
        let mut message = format!("{error}: {source}");
        let mut cause = source.source();
        while let Some(inner) = cause {
            cause = inner.source();
            // The raw-variant marker is already represented by the diagnostic rule.
            if rule == &rules::WLP019 && cause.is_none() {
                break;
            }
            message.push_str(", ");
            message.push_str(&inner.to_string());
        }
        return Diagnostic::error(rule, message)
            .with_host(host)
            .with_location(path);
    }
    let (host, cause) = match error {
        WeftError::Render { host, source, .. } => (*host, source.to_string()),
        WeftError::Frontmatter { label, .. } => (host, label.clone()),
        WeftError::Read { source, .. } => (host, source.to_string()),
        _ => (host, error.to_string()),
    };
    Diagnostic::error(render_rule(error), format!("{error}: {cause}"))
        .with_host(host)
        .with_location(path)
}

fn placement_warning(
    unit: Unit<'_>,
    artifact: &Artifact,
    host: &HostCapabilities,
    resolved: &Resolved<'_>,
) -> miette::Result<Option<Diagnostic>> {
    let diag = match resolved.placement {
        Placement::Pending => Some(diags::opencode_pending(artifact, unit.plugin_name())),
        Placement::Inline if artifact.kind == ArtifactKind::Skill => {
            if let Some(plugin) = unit.plugin_name() {
                if fs::list_assets(unit.source_dir())?.is_empty() {
                    None
                } else {
                    Some(diags::inline_assets(artifact, host.id, plugin))
                }
            } else {
                None
            }
        },
        Placement::Project if unit.project.is_collection() && host.package.is_some() => {
            let path = output_path(resolved, &artifact.frontmatter.name);
            Some(diags::outside_package(
                artifact,
                host.id,
                &path,
                unit.plugin_name(),
            ))
        },
        Placement::Project | Placement::Package | Placement::Inline | Placement::Drop => None,
    };
    Ok(diag)
}

fn skill_asset_copies<'a>(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    unit_assets: &'a [fs::Asset],
    project_root: &'a Path,
) -> impl Iterator<Item = AssetCopy> + 'a {
    let plugin = resolved.plugin.map(str::to_owned);
    let skill_dir = skill_asset_dir(resolved, &artifact.frontmatter.name);
    unit_assets.iter().map(move |asset| AssetCopy {
        plugin: plugin.clone(),
        source: asset.absolute.clone(),
        dest: skill_dir.join(&asset.relative),
        source_path: filesystem_member_path(
            asset
                .absolute
                .strip_prefix(project_root)
                .unwrap_or(&asset.absolute),
        ),
        mode: file_mode(&asset.relative),
    })
}

/// The directory a skill's bundled assets land in, relative to `dist/<host>/`: the parent of its
/// emitted `SKILL.md` path from [`output_path`].
pub(crate) fn skill_asset_dir(resolved: &Resolved<'_>, name: &str) -> PathBuf {
    Path::new(&normalize_separators(&output_path(resolved, name)))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Resolve the final files after the collision gate. Legacy flat assets retain last-wins order.
pub(crate) fn finish_target(
    out: CompileOutput,
    filter: &PluginFilter,
) -> (BTreeMap<PathBuf, Member>, Vec<Diagnostic>) {
    let collisions = super::gate::check(&out);
    finish_target_with_collisions(out, filter, collisions)
}

pub(crate) fn finish_target_with_collisions(
    out: CompileOutput,
    filter: &PluginFilter,
    collisions: Vec<Diagnostic>,
) -> (BTreeMap<PathBuf, Member>, Vec<Diagnostic>) {
    // Lint collects these failures and keeps evaluating the remaining artifacts.
    let render_rejected = out
        .diags
        .iter()
        .any(|d| d.is_error() && (d.rule() == &rules::WLT001 || d.rule() == &rules::WLC003));
    let (mut members, merge_diags) = merge_and_check(out.specs);
    let mut byte_diags = Vec::new();
    for companion in out.companions {
        if let Some(bytes) = companion.bytes {
            if let Some(budget) = companion.budget {
                let path = filesystem_member_path(&companion.path);
                check_hard_bytes(&budget, bytes.len(), &path, out.host.id, &mut byte_diags);
            }
            members.insert(
                companion.path,
                Member {
                    contents: bytes,
                    sources: vec![companion.source],
                    mode: companion.mode,
                    kind: MemberKind::Companion {
                        plugin: companion.plugin,
                        icon: companion.icon,
                    },
                },
            );
        }
    }
    for asset in out.assets {
        if filter.includes(asset.plugin.as_deref()) {
            members.insert(asset.dest, Member::asset(asset.source, asset.mode));
        }
    }
    let mut diags: Vec<_> = collisions
        .into_iter()
        .chain(out.diags)
        .chain(merge_diags)
        .chain(byte_diags)
        .filter(|d| retains(filter, d))
        .chain(out.dependency_role_diags)
        .collect();
    if render_rejected || withholds_target(&diags) {
        discard_hook_route_notices(&mut diags);
    }
    (members, diags)
}

/// A withheld host completes no hook-route changes.
pub(crate) fn discard_hook_route_notices(diags: &mut Vec<Diagnostic>) {
    diags.retain(|d| d.rule() != &rules::WLH005);
}

/// Select known overrides and retain independent findings before deciding whether to render
/// (ADR-0030 D6, ADR-0035 D2).
pub(crate) fn admit_overrides(
    target: &dyn Target,
    (unit, artifact): (Unit<'_>, &Artifact),
    resolved: &Resolved<'_>,
    params: &SelectionParams,
) -> (Option<OverrideView>, Vec<Diagnostic>) {
    let (view, errors) = overrides::select_resolved_for_diagnostics(
        artifact,
        resolved,
        &unit.info().parameters,
        &params.values,
        &params.unresolved,
    );
    let attribute = |finding: Diagnostic| {
        finding
            .with_plugin(unit.plugin_name())
            .with_project_source(&artifact.source_path, &unit.project.root)
    };
    let mut findings: Vec<_> = errors.into_iter().map(attribute).collect();
    let valid = findings.is_empty();
    if let Some(view) = &view {
        findings.extend(mapped_value_findings(
            resolved,
            artifact,
            view,
            &unit.project.root,
        ));
    }
    let guards = match &view {
        Some(view) if valid => target.preflight(artifact, view),
        _ => target.preflight(artifact, &overrides::authored_view(artifact, target.id())),
    };
    let admitted = valid && guards.is_empty() && params.error.is_none();
    findings.extend(guards.into_iter().map(attribute));
    (view.filter(|_| admitted), findings)
}

/// A configurable host restriction (Pi) reported as a WLC003 error naming its leaf, so later
/// artifacts still report; any other validation error stays fatal.
pub(crate) fn restriction_finding(
    error: WeftError,
    artifact: &Artifact,
    plugin: Option<&str>,
    root: &Path,
) -> Result<Diagnostic, WeftError> {
    let (host, path) = match &error {
        WeftError::SubagentRestriction { host, .. } => (*host, None),
        WeftError::AgentOverride { host, path, .. } => (*host, Some(path.clone())),
        _ => return Err(error),
    };
    let finding = Diagnostic::error(&rules::WLC003, error.to_string())
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_host(host)
        .with_plugin(plugin)
        .with_project_source(&artifact.source_path, root);
    Ok(match path {
        Some(path) => finding.guarding(path),
        None => finding,
    })
}

/// An invalid merged contributor keeps its override error despite the filter.
fn retains(filter: &PluginFilter, diag: &Diagnostic) -> bool {
    filter.keeps(diag) || diag.rule() == &rules::WLC016
}

/// Parse raw `--param key=value` flags; values are coerced per unit by [`unit_params`].
pub(crate) fn parse_overrides(raw: &[String]) -> miette::Result<Vec<(String, String)>> {
    Ok(raw
        .iter()
        .map(|r| params::parse_override(r))
        .collect::<Result<Vec<_>, _>>()?)
}

/// The parameter values `unit` renders with: its declared parameters, each overridden by
/// `--param` (coerced where the unit declares the name, a plain string where it does not).
pub(crate) fn unit_params(
    unit: Unit<'_>,
    overrides: &[(String, String)],
) -> miette::Result<ParamValues> {
    Ok(params::resolve(&unit.info().parameters, overrides)?)
}

/// Resolve parser paths against the manifest directory, including synthetic singleton paths.
fn source_entry(artifact: &Artifact, project_root: &Path) -> miette::Result<SourceEntry> {
    let name = &artifact.frontmatter.name;
    let sentinel = format!("<manifest:{name}>");
    let relative = if artifact.source_path == Path::new(&sentinel) {
        Path::new("weaft.yaml")
    } else {
        artifact
            .source_path
            .strip_prefix(project_root)
            .into_diagnostic()
            .wrap_err_with(|| {
                format!(
                    "making source path {} relative to {}",
                    artifact.source_path.display(),
                    project_root.display(),
                )
            })?
    };
    Ok(SourceEntry {
        artifact: name.clone(),
        kind: artifact.kind.serde_name().to_owned(),
        source_path: filesystem_member_path(relative),
    })
}

/// The matrix-driven drop warning for a present `(artifact, host)` pair whose cell is `Drop`.
/// Replaces the v1 hardcoded backend skip (e.g. agents-md subagents) with one generic, data-driven
/// diagnostic naming both the artifact and the host (C-SUPPORT-DISPOSITION).
fn drop_warning(artifact: &Artifact, host_id: &str) -> Diagnostic {
    Diagnostic::warning(
        &rules::WLC001,
        format!(
            "{} `{}` skipped: host `{host_id}` cannot represent its kind",
            artifact.kind.serde_name(),
            artifact.frontmatter.name,
        ),
    )
    .with_artifact(artifact.kind, &artifact.frontmatter.name)
}

/// Warning emitted when `--target <host>` selects a host that a plugin unit narrowed out.
fn target_skipped(plugin: &str, host_id: &str) -> Diagnostic {
    Diagnostic::warning(
        &rules::WLP012,
        format!("plugin `{plugin}` does not target `{host_id}`; skipped"),
    )
    .with_plugin(Some(plugin))
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;
