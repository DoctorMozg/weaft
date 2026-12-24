//! The per-target compile driver shared by `build`, `preview`, `lint` and `tokens`.

use self::CompanionPreparation::{Render, Reserve, Validate};
use super::archive::file_mode;
use super::build::{
    Member, MemberKind, check_hard_bytes, filesystem_member_path, merge_and_check,
    normalize_separators, withholds_target,
};
use super::gate::GateEntry;
use super::plugin_filter::PluginFilter;
use miette::{IntoDiagnostic, WrapErr, bail};
use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use weaft_core::companions::{
    self, CompanionCandidate, CompanionFinding, SourceDiscovery, VariantInventory,
};
use weaft_core::compile::{self, CompanionRender, RenderCtx};
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::dispatch::{
    DependencyParameterError, RoleIdentity, RoleLookup, has_direct_reference_dependency,
};
use weaft_core::fs;
use weaft_core::ir::{Artifact, Project, Unit};
use weaft_core::overrides::{self, OverrideView};
use weaft_core::params::{self, ParamValues, SelectionParams};
use weaft_core::pipeline::emit::{EmittedSpec, output_path};
use weaft_core::pipeline::map::{map_fields, mapped_value_findings};
use weaft_core::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use weaft_core::plugin::{diags, files, package_root};
use weaft_hosts::budget::Budget;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::capability::PluginDisposition;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{self, Rule};
use weaft_hosts::sourcemap::{SourceEntry, SourceMapOmitted};
use weaft_targets::{ArtifactEmission, EmittedFile, InlineArtifact, Target};

/// An emitted spec with its optional source (None for generated manifests/indexes, alignment A10)
/// and the budget assigned to its output path.
pub(crate) struct TaggedSpec {
    pub(super) spec: EmittedSpec,
    pub(super) budget: Option<Budget>,
    pub(super) host_id: &'static str,
    pub(super) source: Option<SourceEntry>,
}

/// Rules emitted by [`compile_target`] that `weaft lint` already owns through its core passes
/// (`lint/targets.rs`), so lint drops the compile copies from [`finish_target`] instead of
/// double-reporting them (plan "Diagnostic ownership", alignment A4).
pub(crate) const COMPILE_OWNED: &[&Rule] = &[&rules::WLP001, &rules::WLP004, &rules::WLP014];

/// A host compile stopped by `error`, with the findings retained before it (ADR-0030 D6).
#[derive(Debug)]
pub(crate) struct CompileFailure {
    pub diags: Vec<Diagnostic>,
    pub error: miette::Report,
    pub(super) param_errors: Vec<miette::Report>,
}

impl CompileFailure {
    /// Whether a retained finding already withholds the host, so `error` joins the report and
    /// later hosts still build (ADR-0031 D4).
    pub(crate) fn withholds(&self) -> bool {
        withholds_target(&self.diags)
    }
}

/// What one compile needs besides the target: the project, parsed `--param` overrides, whether
/// `--target` was passed explicitly, and the active `--plugin` filter.
pub(crate) struct CompileInput<'a> {
    pub project: &'a Project,
    pub overrides: &'a [(String, String)],
    pub explicit_target: bool,
    pub filter: &'a PluginFilter,
    pub(super) flat_params: Option<ParamValues>,
    sources: OnceCell<SourceDiscovery>,
}

impl<'a> CompileInput<'a> {
    pub(crate) fn new(
        project: &'a Project,
        overrides: &'a [(String, String)],
        explicit_target: bool,
        filter: &'a PluginFilter,
    ) -> Self {
        Self {
            project,
            overrides,
            explicit_target,
            filter,
            flat_params: None,
            sources: OnceCell::new(),
        }
    }

    /// Like [`Self::new`], but reuses a discovery the caller already built.
    pub(crate) fn with_sources(
        project: &'a Project,
        overrides: &'a [(String, String)],
        explicit_target: bool,
        filter: &'a PluginFilter,
        sources: SourceDiscovery,
    ) -> Self {
        Self {
            sources: OnceCell::from(sources),
            ..Self::new(project, overrides, explicit_target, filter)
        }
    }

    // Select before package planning so dispatch, collisions and emission see the same inventory.
    pub(super) fn selected_project(
        &self,
        host: &HostCapabilities,
        findings: &mut Vec<Diagnostic>,
    ) -> Option<Project> {
        self.select_guarded_artifacts(host, findings, false)
    }

    fn select_guarded_artifacts(
        &self,
        host: &HostCapabilities,
        findings: &mut Vec<Diagnostic>,
        linting: bool,
    ) -> Option<Project> {
        let mut omitted = BTreeSet::new();
        for unit in self.project.units() {
            if !unit_supports_host(unit, host.id) {
                continue;
            }
            let mut guarded = unit
                .artifacts()
                .iter()
                .filter(|a| a.frontmatter.when.is_some() && a.frontmatter.targets.supports(host.id))
                .peekable();
            if guarded.peek().is_none() {
                continue;
            }
            let included = self.filter.includes(unit.plugin_name());
            let overrides = self.selection_overrides(linting, included);
            let values = params::resolve_for_selection(&unit.info().parameters, &overrides);
            if !linting && included {
                if let Some(error) = &values.error {
                    findings.push(
                        Diagnostic::error(&rules::WLT001, error.to_string())
                            .with_host(host.id)
                            .with_plugin(unit.plugin_name()),
                    );
                }
            }
            for artifact in guarded {
                let cell = resolve(artifact, host, Scope::for_unit(unit));
                if linting && !included && !(cell.layout.merge && cell.writes_file()) {
                    continue;
                }
                let enabled = if linting {
                    compile::lint_artifact_enabled_for(artifact, host, &values)
                } else {
                    compile::artifact_enabled_for(artifact, host, &values.values).map(Some)
                };
                match enabled {
                    Ok(Some(true)) => continue,
                    Ok(_) => (),
                    Err(error) => {
                        // Unselected dependency roles report their errors only on lookup.
                        if !included && cell.is_reference_file() {
                            continue;
                        }
                        if included || (cell.layout.merge && cell.writes_file()) {
                            findings.push(self.condition_finding(
                                artifact,
                                host.id,
                                unit.plugin_name().filter(|_| included),
                                &error,
                            ));
                        }
                    },
                }
                omitted.insert(&artifact.source_path);
            }
        }
        self.without_artifacts(&omitted)
    }

    fn selection_overrides(&self, linting: bool, included: bool) -> Cow<'_, [(String, String)]> {
        if linting && !included {
            Cow::Owned(
                self.overrides
                    .iter()
                    .filter(|(name, _)| self.project.info.parameters.contains_key(name))
                    .cloned()
                    .collect(),
            )
        } else {
            Cow::Borrowed(self.overrides)
        }
    }

    fn condition_finding(
        &self,
        artifact: &Artifact,
        host: &'static str,
        plugin: Option<&str>,
        error: &WeftError,
    ) -> Diagnostic {
        let path = artifact
            .source_path
            .strip_prefix(&self.project.root)
            .unwrap_or(&artifact.source_path);
        Diagnostic::error(&rules::WLT001, artifact_render_message(error))
            .with_host(host)
            .with_plugin(plugin)
            .with_location(filesystem_member_path(path))
    }

    fn without_artifacts(&self, omitted: &BTreeSet<&PathBuf>) -> Option<Project> {
        if omitted.is_empty() {
            return None;
        }
        let mut project = self.project.clone();
        let keep = |artifact: &Artifact| !omitted.contains(&artifact.source_path);
        project.artifacts.retain(keep);
        if let Some(collection) = &mut project.collection {
            for plugin in &mut collection.plugins {
                plugin.artifacts.retain(keep);
            }
        }
        Some(project)
    }

    pub(super) fn for_project<'b>(&'b self, project: &'b Project) -> CompileInput<'b> {
        CompileInput {
            flat_params: self.flat_params.clone(),
            ..CompileInput::with_sources(
                project,
                self.overrides,
                self.explicit_target,
                self.filter,
                self.sources().clone(),
            )
        }
    }

    pub(super) fn sources(&self) -> &SourceDiscovery {
        self.sources
            .get_or_init(|| SourceDiscovery::new(self.project))
    }
}

/// One planned skill-asset copy: `dest` is relative to `dist/<host>/`.
#[derive(Debug, Clone)]
pub(crate) struct AssetCopy {
    pub plugin: Option<String>,
    pub source: PathBuf,
    pub dest: PathBuf,
    pub source_path: String,
    pub mode: u32,
}

pub(super) struct Unrendered {
    pub plugin: Option<String>,
    pub path: PathBuf,
    pub source: Option<SourceEntry>,
}

pub(super) struct Companion {
    pub path: PathBuf,
    pub plugin: Option<String>,
    pub source: SourceEntry,
    pub bytes: Option<Vec<u8>>,
    pub mode: u32,
    pub budget: Option<Budget>,
    pub icon: bool,
    pub origin: FileOrigin,
    pub reserved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FileOrigin {
    Local,
    Shared,
}

/// One target's compile result: the emitted specs, planned asset copies, package metadata inputs,
/// gate inventory and diagnostics.
pub(crate) struct CompileOutput {
    pub is_collection: bool,
    pub host: &'static HostCapabilities,
    pub specs: Vec<TaggedSpec>,
    pub diags: Vec<Diagnostic>,
    pub(super) dependency_role_diags: Vec<Diagnostic>,
    pub assets: Vec<AssetCopy>,
    pub inline: BTreeMap<String, Vec<InlineArtifact>>,
    pub package_paths: BTreeMap<String, Vec<PathBuf>>,
    pub(super) unrendered: Vec<Unrendered>,
    pub(super) companions: Vec<Companion>,
    pub(super) omitted: Vec<SourceMapOmitted>,
    pub(super) incomplete_companion_roots: Vec<String>,
    pub entries: Vec<GateEntry>,
}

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
/// After the per-artifact loop the host's `post_emit` seam runs over the file list; the returned
/// [`TaggedSpec`]s are then merged and byte-checked by `merge_and_check`.
/// Per-target working buffers accumulated across units before `post_emit`.
#[derive(Default)]
struct TargetAcc<'a> {
    mode: CompileMode,
    lint_filter: Option<&'a PluginFilter>,
    files: Vec<ArtifactEmission>,
    diags: Vec<Diagnostic>,
    dependency_role_diags: Vec<Diagnostic>,
    emitted_roles: BTreeSet<PathBuf>,
    checked_role_fields: BTreeSet<(String, PathBuf)>,
    assets: Vec<AssetCopy>,
    inline: BTreeMap<String, Vec<InlineArtifact>>,
    package_paths: BTreeMap<String, Vec<PathBuf>>,
    unrendered: Vec<Unrendered>,
    companions: Vec<Companion>,
    omitted: Vec<SourceMapOmitted>,
    incomplete_companion_roots: Vec<String>,
    entries: Vec<GateEntry>,
    // Budget + host id keyed by normalized emit path: path-scoped metadata that survives any
    // reordering `post_emit` might do, mirroring how `merge_and_check` keys budgets by path.
    path_meta: BTreeMap<String, (Option<Budget>, &'static str)>,
    // Valid override views by (unit, artifact) position, selected before any render.
    views: BTreeMap<(usize, usize), OverrideView>,
    params: BTreeMap<usize, ParamValues>,
    // Selected units whose parameters failed, kept until the compile loop reaches them.
    param_errors: BTreeMap<usize, miette::Report>,
    token_parameter_errors: BTreeMap<usize, miette::Report>,
    token_relevance: BTreeSet<String>,
    token_gates: super::gate::RoleGates,
    token_hook_errors: Vec<Diagnostic>,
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
    ctx: RenderCtx<'a>,
    roles: Rc<RoleLookup<'a>>,
}

impl<'a> UnitRender<'a> {
    fn attempted_dependency(&self, name: &str) -> bool {
        self.roles
            .attempted()
            .iter()
            .any(|role| role.owner != Some(name))
    }

    fn site_roles(&self, isolated: bool) -> Rc<RoleLookup<'a>> {
        if isolated {
            Rc::new(self.roles.isolated())
        } else {
            Rc::clone(&self.roles)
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

pub(super) struct TokenInventory {
    pub output: CompileOutput,
    pub gates: super::gate::RoleGates,
    pub parameter_errors: BTreeMap<usize, miette::Report>,
    pub errors: Vec<miette::Report>,
}

pub(crate) fn compile_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> Result<CompileOutput, CompileFailure> {
    compile(input, target, CompileMode::Build)
}

pub(super) fn compile_zip_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> Result<CompileOutput, CompileFailure> {
    compile(input, target, CompileMode::Zip)
}

pub(super) fn compile_lint_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> Result<CompileOutput, CompileFailure> {
    compile(input, target, CompileMode::Lint)
}

pub(super) fn compile_token_roles(input: &CompileInput<'_>, target: &dyn Target) -> TokenInventory {
    let mut acc = TargetAcc {
        mode: CompileMode::Tokens,
        ..TargetAcc::default()
    };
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
            if let Some(name) = unit.plugin_name() {
                acc.token_gates.block_package(name);
            }
            acc.token_hook_errors.clear();
            errors.push(error);
        }
    }
    let mut relevant = std::mem::take(&mut acc.token_relevance);
    relevant.retain(|name| acc.package_paths.contains_key(name) || acc.inline.contains_key(name));
    let mut gates = std::mem::take(&mut acc.token_gates);
    let parameter_errors = std::mem::take(&mut acc.token_parameter_errors);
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
    acc.record_token_root_names(unit, plugin, host.id);

    // A selected site can make a beneficiary relevant even when its render later fails.
    let params = acc.params.remove(&index).unwrap_or_default();
    let render = UnitRender {
        unit,
        ctx: RenderCtx::with_sources(unit, host, &params, input.sources()),
        roles: Rc::new(RoleLookup::for_tokens(unit, host, &params, input.overrides)),
    };
    let hook_only_root = placement.anchor == AnchorPlacement::HookWithRootDependency;
    let role_relevant = placement.own_role || hook_only_root;
    if let Some(error) = acc.param_errors.remove(&index) {
        // An eligible own role can surface coercion errors before a package is admitted.
        if role_relevant {
            acc.token_relevance.insert(name.to_owned());
            acc.token_parameter_errors
                .entry(index)
                .or_insert_with(|| error.wrap_err(format!("[{name}] {}", host.id)));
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
    let has_anchor = acc.package_paths.contains_key(name) || acc.inline.contains_key(name);
    // A hard rejection still admits prerequisite diagnostics for a potential root caller.
    let rejected_hook_prerequisite = hook_only_root && !acc.token_hook_errors.is_empty();
    if placement.own_role {
        acc.token_relevance.insert(name.to_owned());
    }
    if has_anchor || placement.anchor == AnchorPlacement::NonHook || rejected_hook_prerequisite {
        acc.plan_plugin_files(unit, host, Some(&render), true)?;
    }
    if hook_only_root {
        acc.token_relevance.insert(name.to_owned());
    }
    acc.collect_role_findings(unit, host, &render.roles);

    let hook_errors = std::mem::take(&mut acc.token_hook_errors);
    if acc.token_relevance.contains(name) && !hook_errors.is_empty() {
        acc.token_gates.block_package(name);
        acc.diags.extend(hook_errors);
    }

    if has_anchor {
        acc.publish_roles((index, unit), target, &render)?;
        acc.diags.extend(render.roles.take_warnings());
        acc.collect_role_findings(unit, host, &render.roles);
    }
    Ok(())
}

fn compile(
    input: &CompileInput<'_>,
    target: &dyn Target,
    mode: CompileMode,
) -> Result<CompileOutput, CompileFailure> {
    let mut acc = TargetAcc {
        mode,
        lint_filter: (mode == CompileMode::Lint).then_some(input.filter),
        ..TargetAcc::default()
    };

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
        acc.report_unrepresented_roles(input, target.capabilities());
    }

    target.post_emit(&mut acc.files);
    let emits_packages = input.project.is_collection() && !named && acc.mode != CompileMode::Tokens;
    if emits_packages {
        acc.retain_emitted_package_paths();
    }

    let specs = acc
        .files
        .into_iter()
        .map(|ArtifactEmission { file, source }| {
            let key = normalize_separators(&file.relative_path);
            let (budget, host_id) = acc.path_meta.get(&key).copied().unwrap_or((None, ""));
            // EmittedFile contents are built from a String (text/section/emit_artifact), so the
            // bytes are provably valid UTF-8 — the conversion cannot fail on real input.
            let contents = String::from_utf8(file.contents).expect(
                "emitted files are rendered UTF-8 text (built from String, never raw bytes)",
            );
            TaggedSpec {
                spec: EmittedSpec {
                    relative_path: file.relative_path,
                    contents,
                    merge: file.concatenate,
                    plugin: file.plugin,
                },
                budget,
                host_id,
                source: Some(source),
            }
        })
        .collect();

    acc.omitted
        .sort_by(|a, b| (&a.path, &a.source_path).cmp(&(&b.path, &b.source_path)));
    let mut out = CompileOutput {
        is_collection: input.project.is_collection(),
        host: target.capabilities(),
        specs,
        diags: acc.diags,
        dependency_role_diags: acc.dependency_role_diags,
        assets: acc.assets,
        inline: acc.inline,
        package_paths: acc.package_paths,
        unrendered: acc.unrendered,
        companions: acc.companions,
        omitted: acc.omitted,
        incomplete_companion_roots: acc.incomplete_companion_roots,
        entries: acc.entries,
    };
    if emits_packages {
        super::package::package_stage(input, target, &mut out);
    }
    out
}

pub(super) fn root_name_findings(input: &CompileInput<'_>, target: &dyn Target) -> Vec<Diagnostic> {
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

pub(super) fn shared_name_findings(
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
pub(super) fn selection_findings(
    input: &CompileInput<'_>,
    target: &dyn Target,
    flat_params_failed: bool,
) -> (Vec<Diagnostic>, Vec<miette::Report>) {
    let mut acc = TargetAcc::default();
    let selected = input.selected_project(target.capabilities(), &mut acc.diags);
    let scoped = selected.as_ref().map(|project| input.for_project(project));
    let input = scoped.as_ref().unwrap_or(input);
    acc.preselect(input, target, false);
    acc.diags.retain(|d| retains(input.filter, d));
    // A flat failure is already known even if no artifact needed parameters during selection.
    if flat_params_failed || !acc.param_errors.is_empty() {
        acc.diags
            .extend(failed_host_companion_names(input, target.capabilities()));
    }
    (acc.diags, acc.param_errors.into_values().collect())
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
    let params_failed = !acc.param_errors.is_empty();
    let compiled = if named {
        // Skipped units would have raised their parameter errors lazily (ADR-0030 D6).
        acc.param_errors
            .pop_first()
            .map_or(Ok(()), |(_, error)| Err(error))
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
        && acc.param_errors.remove(&index).is_some()
    {
        return Ok(());
    }
    let host = target.capabilities();
    let params = acc.params.remove(&index);
    let render = params.as_ref().map(|params| UnitRender {
        unit,
        ctx: RenderCtx::with_sources(unit, host, params, input.sources()),
        roles: Rc::new(RoleLookup::new(unit, host, params, input.overrides)),
    });
    let result = compile_unit_artifacts(input, (index, unit), target, acc, render.as_ref())
        .and_then(|reserves_package| {
            if let Some(error) = acc.param_errors.remove(&index) {
                return Err(error);
            }
            let Some(name) = unit.plugin_name() else {
                return Ok(());
            };
            if input.filter.includes(Some(name)) {
                if acc.package_paths.contains_key(name) || acc.inline.contains_key(name) {
                    acc.plan_plugin_files(unit, host, render.as_ref(), true)?;
                    acc.publish_roles(
                        (index, unit),
                        target,
                        render.as_ref().expect("package was rendered"),
                    )?;
                }
            } else if reserves_package {
                acc.plan_plugin_files(unit, host, None, false)?;
                acc.reserve_roles(unit, host)?;
            }
            Ok(())
        });
    if let Some(render) = render {
        acc.diags.extend(render.roles.take_warnings());
        acc.collect_role_findings(unit, host, &render.roles);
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
            if included && acc.param_errors.is_empty() {
                acc.prepare_companions(unit, artifact, &resolved, (sources, Validate))?;
            } else if !included && supported && resolved.writes_file() {
                acc.reserve_artifact(unit, artifact, &resolved, sources)?;
            }
            continue;
        }
        // Selection, rendering and a hook package's root files all use the unit's parameters.
        let render = render.ok_or_else(|| {
            acc.param_errors
                .remove(&index)
                .expect("unit was preselected")
        })?;
        let Some(view) = acc.views.remove(&(index, position)) else {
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

fn unit_supports_host(unit: Unit<'_>, host: &str) -> bool {
    unit.plugin.is_none() || unit.info().targets.supports(host)
}

fn should_render(resolved: &Resolved<'_>, included: bool, in_plugin: bool) -> bool {
    match resolved.placement {
        Placement::Inline => included && in_plugin,
        Placement::Package | Placement::Project => included || resolved.layout.merge,
        Placement::Drop | Placement::Pending => false,
    }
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
    fn record_token_root_names(
        &mut self,
        unit: Unit<'_>,
        plugin: &weaft_core::plugin::Plugin,
        host: &'static str,
    ) {
        let root_files = &plugin.root_files.files;
        if !root_files.errors.is_empty()
            || unit
                .shared_resources()
                .any(|resource| !resource.files.errors.is_empty())
        {
            self.token_gates.block_package(&plugin.name);
        }
        self.diags
            .extend(root_files.diagnostics(unit, &plugin.dir, Some(host)));
    }

    fn retain_emitted_package_paths(&mut self) {
        let emitted_paths: BTreeSet<_> = self
            .files
            .iter()
            .map(|emission| emission.file.relative_path.as_path())
            .chain(
                self.companions
                    .iter()
                    .filter(|companion| companion.bytes.is_some())
                    .map(|companion| companion.path.as_path()),
            )
            .collect();
        self.package_paths.retain(|_, paths| {
            paths.retain(|path| emitted_paths.contains(path.as_path()));
            !paths.is_empty()
        });
    }

    fn publish_roles(
        &mut self,
        (index, unit): (usize, Unit<'_>),
        target: &dyn Target,
        render: &UnitRender<'_>,
    ) -> miette::Result<()> {
        let host = target.capabilities();
        if !has_reference_roles(host) {
            return Ok(());
        }
        let mut own_outputs = BTreeSet::new();
        for (position, artifact) in unit.artifacts().iter().enumerate() {
            let resolved = resolve(artifact, host, Scope::for_unit(unit));
            if !resolved.is_reference_file() || !artifact.frontmatter.targets.supports(host.id) {
                continue;
            }
            let Some(view) = self.views.remove(&(index, position)) else {
                continue;
            };
            if render
                .roles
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
                self.emitted_roles.insert(artifact.source_path.clone());
            }
        }
        for role in render.roles.reached() {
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
            self.push_emitted(&resolved, file, source_entry(artifact, &unit.project.root)?);
            self.emitted_roles.insert(artifact.source_path.clone());
        }
        Ok(())
    }

    fn collect_role_findings(
        &mut self,
        beneficiary: Unit<'_>,
        host: &HostCapabilities,
        lookup: &RoleLookup<'_>,
    ) {
        for finding in dependency_role_findings(lookup) {
            if !self
                .dependency_role_diags
                .iter()
                .any(|known| same_role_finding(known, &finding))
            {
                self.dependency_role_diags.push(finding);
            }
        }
        let Some(name) = beneficiary.plugin_name() else {
            return;
        };
        if self.mode == CompileMode::Tokens
            && lookup
                .attempted()
                .iter()
                .any(|role| role.owner != Some(name))
        {
            self.token_relevance.insert(name.to_owned());
        }
        if self.mode == CompileMode::Lint {
            for role in lookup
                .attempted()
                .into_iter()
                .filter(|role| role.owner != Some(name))
            {
                if self
                    .checked_role_fields
                    .insert((name.to_owned(), role.source_path.to_owned()))
                {
                    let (unit, artifact) = role_source(beneficiary.project, role);
                    let mut findings =
                        weaft_core::lint::reached_role_field_findings(unit, artifact, host);
                    // Core lint already checks required fields on selected sources.
                    if self
                        .lint_filter
                        .is_some_and(|filter| !filter.includes(unit.plugin_name()))
                    {
                        let mut required = Vec::new();
                        weaft_core::lint::required::check_prose(artifact, &mut required);
                        findings.extend(required.into_iter().map(|d| {
                            d.with_host(host.id)
                                .with_plugin(unit.plugin_name())
                                .with_project_source(&artifact.source_path, &unit.project.root)
                        }));
                    }
                    self.dependency_role_diags
                        .extend(findings.into_iter().map(|d| for_beneficiary(d, Some(name))));
                }
            }
        }
    }

    fn reserve_roles(
        &mut self,
        unit: Unit<'_>,
        host: &'static HostCapabilities,
    ) -> miette::Result<()> {
        if !has_reference_roles(host) {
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
            self.unrendered.push(Unrendered {
                plugin: unit.plugin_name().map(str::to_owned),
                path,
                source: Some(source_entry(artifact, &unit.project.root)?),
            });
        }
        Ok(())
    }

    fn report_unrepresented_roles(&mut self, input: &CompileInput<'_>, host: &HostCapabilities) {
        if !has_reference_roles(host) {
            return;
        }
        for unit in input.project.units() {
            if !input.filter.includes(unit.plugin_name()) || !unit_supports_host(unit, host.id) {
                continue;
            }
            if unit
                .plugin_name()
                .is_some_and(|name| self.package_paths.contains_key(name))
            {
                continue;
            }
            for role in unit.agents().filter(|role| {
                resolve(role, host, Scope::for_unit(unit)).is_reference_file()
                    && role.frontmatter.targets.supports(host.id)
                    && !self.emitted_roles.contains(&role.source_path)
            }) {
                let path = role
                    .source_path
                    .strip_prefix(&unit.project.root)
                    .expect("authored role is in the project");
                let name = &role.frontmatter.name;
                self.diags.push(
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
    }

    fn record_artifact(
        &mut self,
        unit: Unit<'_>,
        artifact: &Artifact,
        resolved: &Resolved<'_>,
        (host, unit_assets): (&HostCapabilities, &mut Option<Vec<fs::Asset>>),
    ) -> miette::Result<()> {
        validate_zip_layout_name(self.mode == CompileMode::Zip, artifact, resolved)?;
        self.entries.push(GateEntry {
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
            plan_skill_assets(resolved, artifact, assets, self, &unit.project.root);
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
        // A host overriding post_emit would need to resolve its post-emit paths here too.
        self.unrendered.push(Unrendered {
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
            .chain(std::mem::take(&mut self.dependency_role_diags))
            .collect();
        let param_errors = std::mem::take(&mut self.param_errors)
            .into_values()
            .collect();
        CompileFailure {
            diags,
            error,
            param_errors,
        }
    }

    /// Retain selected drop and override findings before an independent failure can stop the host.
    fn preselect(&mut self, input: &CompileInput<'_>, target: &dyn Target, report_drops: bool) {
        let host = target.capabilities();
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
                    self.diags
                        .push(drop_warning(artifact, host.id).with_plugin(plugin));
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
                        &input.selection_overrides(self.mode == CompileMode::Lint, included),
                    ),
                });
                let (view, findings) = admit_overrides(target, (unit, artifact), &resolved, params);
                self.diags.extend(findings);
                if let Some(view) = view {
                    self.views.insert((index, position), view);
                }
            }
            if let Some(params) = params {
                if let Some(error) = params.error {
                    self.param_errors.insert(index, error.into());
                } else {
                    self.params.insert(index, params.values);
                }
            }
        }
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
        match compile::render_scoped(artifact, &render.ctx, &render.roles) {
            Ok(body) => Ok(Some(body)),
            Err(error)
                if retain_dependency_parameter_error(&mut self.token_parameter_errors, &error) =>
            {
                Ok(None)
            },
            Err(error @ WeftError::Render { host, .. }) => {
                let diagnose =
                    self.mode.collects_render_errors() || compile::is_raw_variant_include(&error);
                let relevant = self.mode != CompileMode::Tokens
                    || resolved.is_reference_file()
                    || (resolved.plugin.is_some() && is_blocked_include(&error))
                    || !render.roles.last_requests().is_empty();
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
                self.inline
                    .entry(plugin.to_owned())
                    .or_default()
                    .push(InlineArtifact {
                        kind: artifact.kind,
                        name: artifact.frontmatter.name.clone(),
                        description: artifact.frontmatter.description.clone(),
                        body,
                        fields: mapped,
                    });
            }
            return Ok(CompanionPlan::Select(render));
        }

        let framed = target.frame_artifact(resolved, mapped, &body);
        let file = target.emit_artifact(resolved, &artifact.frontmatter.name, framed);
        self.push_emitted(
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
        let published = super::package::hooks::publish(
            artifact,
            target.capabilities(),
            resolved.plugin,
            &source.source_path,
        )?;
        if self.mode == CompileMode::Tokens {
            self.token_hook_errors.extend(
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
            self.push_emitted(resolved, file, source);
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
        self.companions.push(Companion {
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

    fn push_emitted(&mut self, resolved: &Resolved<'_>, file: EmittedFile, source: SourceEntry) {
        if resolved.placement == Placement::Package {
            if let Some(plugin) = resolved.plugin {
                self.package_paths
                    .entry(plugin.to_owned())
                    .or_default()
                    .push(file.relative_path.clone());
            }
        }
        let key = normalize_separators(&file.relative_path);
        self.path_meta
            .entry(key)
            .or_insert((resolved.cell.budget, resolved.host_id));
        self.files.push(ArtifactEmission { file, source });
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
        let scoped = UnitRender {
            unit,
            ctx: RenderCtx::with_sources(unit, host, render.ctx.params, &probe.sources),
            roles: render.site_roles(malformed),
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
        self.collect_role_findings(unit, host, &scoped.roles);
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
        if !self.param_errors.is_empty() {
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
                    self.incomplete_companion_roots
                        .push(filesystem_member_path(&directory));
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
            && self.param_errors.is_empty()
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
        if self.token_relevance.contains(name)
            || render.is_some_and(|r| r.attempted_dependency(name))
        {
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
        self.companions.push(Companion {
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
            Some(root) => compile::render_shared_markdown_scoped(file, root, ctx, &render.roles),
            None => compile::render_plugin_markdown_scoped(file, ctx, &render.roles),
        };
        let incidental = self.mode == CompileMode::Tokens
            && result.is_err()
            && render.roles.last_requests().is_empty()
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
            self.package_paths
                .entry(plugin.to_owned())
                .or_default()
                .push(path.to_path_buf());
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
        let mut requested = false;
        let bytes = if self.mode == CompileMode::Tokens
            && matches!(plan, CompanionPlan::Select(_))
            && !candidate.is_markdown()
        {
            None
        } else if let CompanionPlan::Select(render) | CompanionPlan::Diagnose(render) = plan {
            let diagnose_only = matches!(plan, CompanionPlan::Diagnose(_));
            if diagnose_only && !candidate.is_markdown() {
                return Ok(false);
            }
            // Checking a failed skill's companion cannot commit its dependency copies.
            let lookup = render.site_roles(diagnose_only);
            let result = compile::render_companion_scoped(owner, candidate, &render.ctx, &lookup);
            requested = self.mode == CompileMode::Tokens && !lookup.last_requests().is_empty();
            if diagnose_only {
                self.collect_role_findings(render.unit, render.ctx.host, &lookup);
                if result.is_ok() {
                    return Ok(requested);
                }
            }
            let relevant = self.mode != CompileMode::Tokens
                || requested
                || result.as_ref().is_err_and(required_companion_error);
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
        self.companions.push(Companion {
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
                self.omitted.push(SourceMapOmitted {
                    path: filesystem_member_path(path),
                    source_path: source_path.to_owned(),
                    when,
                });
                Ok(None)
            },
            Err(error)
                if retain_dependency_parameter_error(&mut self.token_parameter_errors, &error) =>
            {
                Ok(None)
            },
            Err(error) => {
                let diagnose =
                    self.mode.collects_render_errors() || compile::is_raw_variant_include(&error);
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

pub(super) fn companion_skill_dir(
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

fn artifact_render_message(error: &WeftError) -> String {
    let WeftError::Render { source, .. } = error else {
        return error.to_string();
    };
    let expression = source
        .range()
        .and_then(|range| source.template_source()?.get(range))
        .filter(|text| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.'))
        });
    let mut message = match expression {
        Some(expression) => format!("{error}: {source} at `{expression}`"),
        None => format!("{error}: {source}"),
    };
    if let Some(error) = nested_render_error(error) {
        message.push_str(", ");
        message.push_str(&artifact_render_message(error));
    }
    message
}

fn nested_render_error(error: &WeftError) -> Option<&WeftError> {
    let WeftError::Render { source, .. } = error else {
        return None;
    };
    let mut cause = source.source();
    while let Some(inner) = cause {
        if let Some(error @ WeftError::Render { .. }) = inner.downcast_ref::<WeftError>() {
            return Some(error);
        }
        cause = inner.source();
    }
    None
}

pub(super) fn has_reference_roles(host: &HostCapabilities) -> bool {
    host.kinds.get(ArtifactKind::Subagent).plugin.disposition == PluginDisposition::ReferenceFile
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

fn for_beneficiary(mut diagnostic: Diagnostic, beneficiary: Option<&str>) -> Diagnostic {
    if let Some(name) = beneficiary {
        diagnostic.message.push_str(" for beneficiary `");
        diagnostic.message.push_str(name);
        diagnostic.message.push('`');
    }
    diagnostic
}

pub(super) fn same_role_finding(a: &Diagnostic, b: &Diagnostic) -> bool {
    a.rule() == b.rule() && a.host == b.host && a.location == b.location && a.message == b.message
}

pub(super) fn dependency_role_findings(
    lookup: &RoleLookup<'_>,
) -> impl Iterator<Item = Diagnostic> {
    lookup.findings().into_iter().filter_map(|finding| {
        (finding.beneficiary != finding.diagnostic.plugin.as_deref())
            .then(|| for_beneficiary(finding.diagnostic, finding.beneficiary))
    })
}

fn retain_dependency_parameter_error(
    errors: &mut BTreeMap<usize, miette::Report>,
    error: &WeftError,
) -> bool {
    let Some(cause) = DependencyParameterError::from_render(error) else {
        return false;
    };
    errors.entry(cause.owner).or_insert_with(|| {
        miette::Report::from(cause.diagnostic())
            .wrap_err(format!("[{}] {}", cause.plugin, cause.host))
    });
    true
}

pub(super) fn artifact_token_render_error(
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
    if compile::is_raw_variant_include(error) {
        &rules::WLP019
    } else {
        &rules::WLT001
    }
}

fn required_companion_error(error: &WeftError) -> bool {
    is_blocked_include(error) || compile::is_operation_failure(error)
}

fn is_blocked_include(error: &WeftError) -> bool {
    compile::is_raw_variant_include(error) || companions::is_rejected_companion_include(error)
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

fn plan_skill_assets(
    resolved: &Resolved<'_>,
    artifact: &Artifact,
    unit_assets: &[fs::Asset],
    acc: &mut TargetAcc,
    project_root: &Path,
) {
    let skill_dir = skill_asset_dir(resolved, &artifact.frontmatter.name);
    for asset in unit_assets {
        acc.assets.push(AssetCopy {
            plugin: resolved.plugin.map(str::to_owned),
            source: asset.absolute.clone(),
            dest: skill_dir.join(&asset.relative),
            source_path: filesystem_member_path(
                asset
                    .absolute
                    .strip_prefix(project_root)
                    .unwrap_or(&asset.absolute),
            ),
            mode: file_mode(&asset.relative),
        });
    }
}

/// The directory a skill's bundled assets land in, relative to `dist/<host>/`: the parent of its
/// emitted `SKILL.md` path from [`output_path`].
pub(super) fn skill_asset_dir(resolved: &Resolved<'_>, name: &str) -> PathBuf {
    Path::new(&normalize_separators(&output_path(resolved, name)))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Resolve the final files after the collision gate. Legacy flat assets retain last-wins order.
pub(super) fn finish_target(
    out: CompileOutput,
    filter: &PluginFilter,
) -> (BTreeMap<PathBuf, Member>, Vec<Diagnostic>) {
    let collisions = super::gate::check(&out);
    finish_target_with_collisions(out, filter, collisions)
}

pub(super) fn finish_target_with_collisions(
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
pub(super) fn discard_hook_route_notices(diags: &mut Vec<Diagnostic>) {
    diags.retain(|d| d.rule() != &rules::WLH005);
}

/// Select known overrides and retain independent findings before deciding whether to render
/// (ADR-0030 D6, ADR-0035 D2).
pub(super) fn admit_overrides(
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
pub(super) fn restriction_finding(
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
mod tests {
    use super::{CompileOutput, finish_target, unit_params};
    use crate::commands::plugin_filter::PluginFilter;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;
    use weaft_core::diag::Diagnostic;
    use weaft_core::ir::{Parameter, Project, ProjectInfo, Targets, Unit};
    use weaft_core::params::ParamValue;
    use weaft_core::plugin::{Collection, Plugin, PluginManifest};
    use weaft_hosts::rules;

    #[test]
    fn tokens_retains_selected_raw_companion_metadata_without_payload() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        let skill = "plugins/alpha/skills/entry";
        let destination = PathBuf::from(format!("{skill}/references/payload.bin"));
        let source = format!("{skill}/references/payload##codex.bin");
        std::fs::create_dir_all(root.join(skill).join("references")).unwrap();
        std::fs::write(
            root.join("weaft.yaml"),
            "name: probe\nversion: 0.1.0\nplugins_dir: plugins\ntargets: {supported: [codex]}\n",
        )
        .unwrap();
        std::fs::write(
            root.join("plugins/alpha/plugin.yaml"),
            "description: Alpha package.\nversion: 1.0.0\nauthor: {name: Test}\n",
        )
        .unwrap();
        std::fs::write(
            root.join(skill).join("SKILL.md"),
            "---\nname: entry\ndescription: Entry skill.\n---\nBody.\n",
        )
        .unwrap();
        std::fs::write(root.join(&source), b"raw payload").unwrap();

        let project = weaft_core::parse::load_project(root).unwrap();
        let input = super::CompileInput::new(&project, &[], true, &PluginFilter::All);
        let target = weaft_targets::target_by_id("codex").unwrap();
        let inventory = super::compile_token_roles(&input, target);
        assert!(inventory.errors.is_empty());
        let output = inventory.output;
        assert!(
            output.package_paths["alpha"].contains(&PathBuf::from(format!("{skill}/SKILL.md")))
        );
        assert!(output.package_paths["alpha"].contains(&destination));
        let matching: Vec<_> = output
            .companions
            .iter()
            .filter(|item| item.path == destination)
            .collect();
        let [claim] = matching.as_slice() else {
            panic!("expected one companion claim, found {}", matching.len());
        };
        assert_eq!(claim.plugin.as_deref(), Some("alpha"));
        assert_eq!(claim.source.source_path, source);
        assert_eq!(claim.mode, 0o644);
        assert!(claim.bytes.is_none());
    }

    fn info(parameters: BTreeMap<String, Parameter>) -> ProjectInfo {
        ProjectInfo {
            name: "fx".into(),
            version: "0.1.0".into(),
            description: String::new(),
            meta: Default::default(),
            targets: Targets::default(),
            parameters,
            model_profiles: BTreeMap::new(),
            template_imports: Vec::new(),
            shared_resources: Vec::new(),
            settings: None,
            mcp_servers: BTreeMap::new(),
            ignore: Vec::new(),
            plugin: None,
            lint: None,
            plugins_dir: None,
            marketplace: None,
        }
    }

    #[test]
    fn unit_params_override_wins() {
        let strictness = Parameter::String {
            default: Some("high".into()),
            description: None,
        };
        let alpha = Plugin {
            name: "alpha".into(),
            dir: PathBuf::from("/r/plugins/alpha"),
            manifest: PluginManifest::default(),
            info: info(BTreeMap::from([("strictness".to_owned(), strictness)])),
            artifacts: Vec::new(),
            shadowed_skills: Vec::new(),
            root_files: Default::default(),
        };
        let project = Project {
            info: info(BTreeMap::new()),
            artifacts: Vec::new(),
            root: PathBuf::from("/r"),
            collection: Some(Collection {
                plugins_dir: PathBuf::from("/r/plugins"),
                marketplace: None,
                shared_resources: Vec::new(),
                plugins: vec![alpha],
            }),
            warnings: Vec::new(),
        };
        let unit: Unit<'_> = project.units()[1];
        let string = |s: &str| ParamValue::String(s.to_owned());

        let defaults = unit_params(unit, &[]).unwrap();
        assert_eq!(defaults.get("strictness"), Some(&string("high")));

        let low = unit_params(unit, &[("strictness".into(), "low".into())]).unwrap();
        assert_eq!(low.get("strictness"), Some(&string("low")));

        let extra = unit_params(unit, &[("mode".into(), "fast".into())]).unwrap();
        assert_eq!(extra.get("mode"), Some(&string("fast")));
        assert_eq!(extra.get("strictness"), Some(&string("high")));
    }

    #[test]
    fn finish_target_filters_plugin_diags_and_keeps_untagged() {
        let out = CompileOutput {
            is_collection: false,
            host: weaft_hosts::capability::by_id("claude-code").unwrap(),
            specs: Vec::new(),
            diags: vec![
                Diagnostic::warning(&rules::WLC001, "alpha drop").with_plugin(Some("alpha")),
                Diagnostic::warning(&rules::WLC001, "beta drop").with_plugin(Some("beta")),
                Diagnostic::warning(&rules::WLC001, "root drop"),
            ],
            dependency_role_diags: Vec::new(),
            assets: Vec::new(),
            inline: BTreeMap::new(),
            package_paths: BTreeMap::new(),
            unrendered: Vec::new(),
            companions: Vec::new(),
            omitted: Vec::new(),
            incomplete_companion_roots: Vec::new(),
            entries: Vec::new(),
        };
        let filter = PluginFilter::Only(BTreeSet::from(["alpha".to_owned()]));
        let (_, diags) = finish_target(out, &filter);
        let messages: Vec<&str> = diags.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["alpha drop", "root drop"]);
    }

    #[test]
    fn asset_plan_flat_matches_today() {
        let root = std::env::temp_dir().join(format!("weaft-asset-plan-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&root));
        std::fs::create_dir_all(root.join("skills")).unwrap();
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(
            root.join("weaft.yaml"),
            "name: flat\nversion: 0.1.0\ntargets:\n  supported: [claude-code, codex]\n",
        )
        .unwrap();
        std::fs::write(
            root.join("skills/s.md"),
            "---\nname: s\ndescription: Skill s.\n---\nBody.\n",
        )
        .unwrap();
        std::fs::write(root.join("assets/a.txt"), "hello\n").unwrap();

        let project = weaft_core::parse::load_project(&root).unwrap();
        let filter = PluginFilter::All;
        let input = super::CompileInput::new(&project, &[], false, &filter);

        let claude = weaft_targets::target_by_id("claude-code").unwrap();
        let out_claude = super::compile_target(&input, claude).unwrap();
        assert_eq!(out_claude.assets.len(), 1);
        assert_eq!(out_claude.assets[0].plugin, None);
        assert_eq!(out_claude.assets[0].dest, PathBuf::from("skills/s/a.txt"));

        let codex = weaft_targets::target_by_id("codex").unwrap();
        let out_codex = super::compile_target(&input, codex).unwrap();
        assert_eq!(out_codex.assets.len(), 1);
        assert_eq!(out_codex.assets[0].plugin, None);
        assert_eq!(
            out_codex.assets[0].dest,
            PathBuf::from(".agents/skills/s/a.txt")
        );

        drop(std::fs::remove_dir_all(&root));
    }
}

#[cfg(test)]
mod antigravity_candidate_tests;
