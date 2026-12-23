//! `weaft build` — compile skills and subagents to host-specific files under `dist/`.

use super::archive::{
    ArchiveEntry, ArchiveOrigin, EntryKind, publish_archive, validate_inventory_with_origins,
};
use super::fence::join_sections;
use super::gate::containment::{self, HookOutputs};
use super::package::{logical_duplicates, withholds_host};
use super::pipeline::{
    CompileInput, CompileOutput, TaggedSpec, compile_target, compile_zip_target,
    discard_hook_route_notices, finish_target, parse_overrides, selection_findings, unit_params,
};
use super::plugin_filter::{PluginArgs, PluginFilter};
use super::{DiagTally, report, write_file, write_member};
use miette::{IntoDiagnostic, WrapErr};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::ir::Project;
use weaft_core::{fs, lint};
use weaft_hosts::budget::{Budget, BudgetSeverity, BudgetUnit};
use weaft_hosts::capability;
use weaft_hosts::rules;
use weaft_hosts::sourcemap::{
    SourceEntry, SourceMap, SourceMapFile, SourceMapOmitted, VERSION, fnv1a64_hex, sidecar_path,
};
use weaft_targets::Target;

#[derive(clap::Args)]
pub struct Args {
    /// Build only this target id (default: every target the project supports).
    #[arg(long)]
    pub target: Option<String>,
    /// Output directory.
    #[arg(long, default_value = "dist")]
    pub out: PathBuf,
    /// Override a declared parameter, repeatable: `--param key=value`.
    #[arg(long = "param", value_name = "KEY=VALUE")]
    pub params: Vec<String>,
    /// Write source maps alongside host directories.
    #[arg(long)]
    pub sourcemap: bool,
    /// Write HOST.zip in the output directory.
    #[arg(long, requires = "target", conflicts_with = "sourcemap")]
    pub zip: bool,
    #[command(flatten)]
    pub plugins: PluginArgs,
}

pub fn run(manifest: &Path, args: &Args) -> miette::Result<ExitCode> {
    run_with_targets(manifest, args, weaft_targets::target_for_host)
}

pub(super) fn run_with_targets(
    manifest: &Path,
    args: &Args,
    lookup: TargetLookup,
) -> miette::Result<ExitCode> {
    if args.sourcemap && !args.plugins.names().is_empty() {
        // ADR-0014 §4: a filtered build would overwrite the map with a partial one.
        return Err(miette::miette!(
            "`--sourcemap` cannot be combined with `--plugin`: a filtered build would replace \
             the source map with a partial one"
        ));
    }
    let project = super::load(manifest)?;
    if args.zip && !args.plugins.names().is_empty() && project.info.shared_resources.is_empty() {
        clap::Error::raw(
            clap::error::ErrorKind::ArgumentConflict,
            "the argument '--zip' cannot be used with '--plugin <NAME>'",
        )
        .print()
        .into_diagnostic()?;
        return Ok(ExitCode::from(2));
    }
    let filter = PluginFilter::from_names(&project, args.plugins.names())?;
    let overrides = parse_overrides(&args.params)?;
    let targets = select_targets(&project, args.target.as_deref(), lookup);
    let mut input = CompileInput::new(&project, &overrides, args.target.is_some(), &filter);
    validate_flat_compile_params(&mut input, targets.iter().flatten().copied())?;
    let targets = targets?;
    if report_logical_duplicates(&input, &targets) {
        return Ok(ExitCode::FAILURE);
    }

    let mut all_diags: Vec<Diagnostic> = project.warnings.clone();
    let mut total_files = 0usize;
    let mut inspection_failed = false;

    for target in &targets {
        if args.zip {
            return build_zip(&input, *target, &args.out);
        }
        total_files += build_directory_target(
            &input,
            *target,
            args,
            &mut all_diags,
            &mut inspection_failed,
        )?;
    }

    let tally = report_build_diagnostics(&mut all_diags);
    eprintln!(
        "built {total_files} file(s) for {} target(s) → {}",
        targets.len(),
        args.out.display()
    );

    Ok(if tally.has_errors() || inspection_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn report_build_diagnostics(diags: &mut Vec<Diagnostic>) -> DiagTally {
    // Each host pass already groups affected plugins by field. Repeated passes use the same input.
    let is_metadata = |diag: &Diagnostic| diag.rule() == &rules::WLP023;
    diags.sort_by(|a, b| {
        is_metadata(a).cmp(&is_metadata(b)).then_with(|| {
            if is_metadata(a) && is_metadata(b) {
                (&a.host, &a.message).cmp(&(&b.host, &b.message))
            } else {
                std::cmp::Ordering::Equal
            }
        })
    });
    diags.dedup_by(|a, b| {
        is_metadata(a) && is_metadata(b) && a.host == b.host && a.message == b.message
    });
    report(diags)
}

fn build_directory_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
    args: &Args,
    all_diags: &mut Vec<Diagnostic>,
    inspection_failed: &mut bool,
) -> miette::Result<usize> {
    let Some(mut compiled) = compile_host(input, target, all_diags)? else {
        return Ok(0);
    };
    let omitted = std::mem::take(&mut compiled.omitted);
    let hooks = HookOutputs::capture(&compiled, input.project, input.filter);
    let (members, mut target_diags) = finish_target(compiled, input.filter);
    let mut inspection_errors = Vec::new();
    if target.id() == "codex" && input.project.is_collection() {
        let inspection =
            inspect_codex_package_manifests(&members, Some((&args.out.join(target.id()), input)));
        inspection_errors = inspection.errors;
        if !inspection.conflicts.is_empty() || !inspection_errors.is_empty() {
            discard_hook_route_notices(&mut target_diags);
            target_diags.extend(inspection.conflicts);
        }
    }
    let withhold = withholds_target(&target_diags);
    all_diags.extend(target_diags);
    if !inspection_errors.is_empty() {
        *inspection_failed = true;
        for error in inspection_errors {
            eprintln!("{error:?}");
        }
        return Ok(0);
    }
    if withhold {
        return Ok(0);
    }
    let written = hooks
        .check(&args.out, target.id(), members.keys())
        .and_then(|unsafe_output| {
            if let Some(diag) = unsafe_output {
                all_diags.push(diag);
                Ok(0)
            } else {
                write_target(target, args, members, omitted, hooks.carries_hooks())
            }
        });
    written.inspect_err(|_| {
        report_build_diagnostics(all_diags);
    })
}

/// The collection-wide duplicate gate also reports findings from each distinct selected host.
pub(super) fn report_logical_duplicates(input: &CompileInput<'_>, targets: &[&dyn Target]) -> bool {
    if !input.project.is_collection() {
        return false;
    }
    let duplicates = logical_duplicates(input.project, targets, input.overrides);
    if duplicates.is_empty() {
        return false;
    }
    let mut diags = input.project.warnings.clone();
    diags.extend(duplicates);
    let mut param_errors = Vec::new();
    let mut seen = BTreeSet::new();
    for &target in targets {
        if seen.insert(target.id()) {
            let (findings, errors) = selection_findings(input, target, false);
            diags.extend(findings);
            param_errors.extend(errors);
        }
    }
    report(&diags);
    report_param_errors(&param_errors);
    true
}

pub(super) fn report_param_errors(errors: &[miette::Report]) {
    for error in errors {
        eprintln!("{error:?}");
    }
}

/// Compile one host. When its retained findings already withhold it, print the compile error
/// beside them and let later hosts build; otherwise the error stops the build (ADR-0031 D4).
fn compile_host(
    input: &CompileInput<'_>,
    target: &dyn Target,
    all_diags: &mut Vec<Diagnostic>,
) -> miette::Result<Option<CompileOutput>> {
    let failure = match compile_target(input, target) {
        Ok(compiled) => return Ok(Some(compiled)),
        Err(failure) => failure,
    };
    let withholds = failure.withholds();
    all_diags.extend(failure.diags);
    if !withholds {
        report_build_diagnostics(all_diags);
    }
    report_param_errors(&failure.param_errors);
    if withholds {
        eprintln!("{:?}", failure.error);
        Ok(None)
    } else {
        Err(failure.error)
    }
}

fn build_zip(
    input: &CompileInput<'_>,
    target: &dyn Target,
    out: &Path,
) -> miette::Result<ExitCode> {
    let compiled = match compile_zip_target(input, target) {
        Ok(compiled) => compiled,
        Err(failure) => {
            // Project-load warnings and retained findings would otherwise be lost behind it.
            let mut diags = input.project.warnings.clone();
            diags.extend(failure.diags);
            report(&diags);
            report_param_errors(&failure.param_errors);
            return Err(failure.error);
        },
    };
    // Check original path spellings before merge normalizes separators.
    let archive_paths = validate_inventory_with_origins(compiled.claims().map(|claim| {
        (
            claim.path,
            EntryKind::File,
            Some(ArchiveOrigin {
                authored: claim.authored.unwrap_or("generated output"),
                companion: claim.companion,
                provenance: claim.provenance,
            }),
        )
    }));
    let (members, target_diags) = finish_target(compiled, input.filter);
    let mut diags = input.project.warnings.clone();
    diags.extend(target_diags);
    if target.id() == "codex" && input.project.is_collection() {
        diags.extend(inspect_codex_package_manifests(&members, None).conflicts);
    }
    if archive_paths.is_err() || diags.iter().any(Diagnostic::is_error) {
        discard_hook_route_notices(&mut diags);
    }
    let tally = report(&diags);
    archive_paths?;
    if tally.has_errors() {
        return Ok(ExitCode::FAILURE);
    }

    let entries: Vec<_> = members
        .into_iter()
        .map(|(path, member)| {
            match member.kind {
                MemberKind::LegacyAsset(source) => ArchiveEntry::file(path, source),
                _ => ArchiveEntry::bytes(path, member.contents),
            }
            .with_mode(member.mode)
        })
        .collect();
    let archive = out.join(format!("{}.zip", target.id()));
    publish_archive(&archive, &entries)?;
    eprintln!("built {} file(s) → {}", entries.len(), archive.display());
    Ok(ExitCode::SUCCESS)
}

struct CodexManifestInspection {
    conflicts: Vec<Diagnostic>,
    errors: Vec<miette::Report>,
}

#[derive(Default)]
struct CodexPackageCandidate {
    staged_conflict: bool,
    required_directory: bool,
}

fn inspect_codex_package_manifests(
    members: &BTreeMap<PathBuf, Member>,
    retained: Option<(&Path, &CompileInput<'_>)>,
) -> CodexManifestInspection {
    let mut candidates = staged_codex_packages(members);
    let mut errors = Vec::new();
    let packages = retained.and_then(|(host_output, input)| {
        // HookOutputs can check any selected plugin, including one with no staged members.
        if let Some(collection) = &input.project.collection {
            for plugin in &collection.plugins {
                if input.filter.includes(Some(&plugin.name)) {
                    candidates
                        .entry(plugin.name.as_str().into())
                        .or_default()
                        .required_directory = true;
                }
            }
        }
        let full_scan = !input.filter.is_filtered();
        match inspect_codex_package_parent(host_output, full_scan, !candidates.is_empty()) {
            Ok(Some(packages)) => {
                if full_scan {
                    collect_retained_codex_packages(&packages, &mut candidates, &mut errors);
                }
                Some(packages)
            },
            Ok(None) => None,
            Err(error) => {
                errors.push(error);
                None
            },
        }
    });

    let mut conflicts = Vec::new();
    for (plugin, candidate) in candidates {
        let relative = Path::new("plugins").join(&plugin).join("plugin.json");
        let existing = packages.as_ref().is_some_and(|packages| {
            match inspect_codex_package(&packages.join(&plugin), &candidate) {
                Ok(found) => found,
                Err(error) => {
                    errors.push(error);
                    false
                },
            }
        });
        if candidate.staged_conflict || existing {
            let path = filesystem_member_path(&relative);
            let mut diagnostic = Diagnostic::error(
                &rules::WLP002,
                format!(
                    "codex: `{path}` conflicts with the Legacy .codex-plugin/plugin.json manifest"
                ),
            )
            .with_host("codex")
            .with_plugin(plugin.to_str());
            if existing {
                diagnostic = diagnostic.with_help("Build into a fresh directory with `--out`.");
            }
            conflicts.push(diagnostic);
        }
    }
    CodexManifestInspection { conflicts, errors }
}

fn staged_codex_packages(
    members: &BTreeMap<PathBuf, Member>,
) -> BTreeMap<OsString, CodexPackageCandidate> {
    let mut candidates = BTreeMap::<OsString, CodexPackageCandidate>::new();
    for path in members.keys() {
        let Ok(relative) = path.strip_prefix("plugins") else {
            continue;
        };
        let mut components = relative.components();
        let Some(std::path::Component::Normal(plugin)) = components.next() else {
            continue;
        };
        if components.as_path().as_os_str().is_empty() {
            continue;
        }
        let candidate = candidates.entry(plugin.to_owned()).or_default();
        candidate.required_directory = true;
        candidate.staged_conflict |= components.as_path().starts_with("plugin.json");
    }
    candidates
}

fn inspect_codex_package_parent(
    host: &Path,
    full_scan: bool,
    has_candidates: bool,
) -> miette::Result<Option<PathBuf>> {
    let host_exists = match codex_directory_exists(host, true) {
        // Leave a regular-file --out to the shared destination check.
        Err(error)
            if error.kind() == ErrorKind::NotADirectory
                && host.parent().is_some_and(Path::is_file) =>
        {
            return Ok(None);
        },
        result => result
            .into_diagnostic()
            .wrap_err_with(|| format!("inspecting Codex directory {}", host.display()))?,
    };
    if !host_exists || !(full_scan || has_candidates) {
        return Ok(None);
    }

    let packages = host.join("plugins");
    match codex_directory_exists(&packages, true) {
        Ok(exists) => Ok(exists.then_some(packages)),
        Err(error) => {
            let operation = if full_scan && is_symlink_loop(&error) {
                "listing retained Codex packages in"
            } else {
                "inspecting Codex directory"
            };
            Err(error)
                .into_diagnostic()
                .wrap_err_with(|| format!("{operation} {}", packages.display()))
        },
    }
}

fn collect_retained_codex_packages(
    packages: &Path,
    candidates: &mut BTreeMap<OsString, CodexPackageCandidate>,
    errors: &mut Vec<miette::Report>,
) {
    let listing = || format!("listing retained Codex packages in {}", packages.display());
    match std::fs::read_dir(packages)
        .into_diagnostic()
        .wrap_err_with(listing)
    {
        Ok(entries) => {
            for entry in entries {
                match entry.into_diagnostic().wrap_err_with(listing) {
                    Ok(entry) => {
                        candidates.entry(entry.file_name()).or_default();
                    },
                    Err(error) => errors.push(error),
                }
            }
        },
        Err(error) => errors.push(error),
    }
}

fn inspect_codex_package(
    package: &Path,
    candidate: &CodexPackageCandidate,
) -> miette::Result<bool> {
    let manifest = package.join("plugin.json");
    let checking_manifest = || format!("checking Codex package manifest {}", manifest.display());
    match codex_directory_exists(package, candidate.required_directory) {
        Ok(true) if !candidate.staged_conflict => match std::fs::symlink_metadata(&manifest) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error)
                .into_diagnostic()
                .wrap_err_with(checking_manifest),
        },
        Ok(_) => Ok(false),
        Err(error) if is_symlink_loop(&error) => Err(error)
            .into_diagnostic()
            .wrap_err_with(checking_manifest),
        Err(error) => Err(error)
            .into_diagnostic()
            .wrap_err_with(|| format!("inspecting Codex directory {}", package.display())),
    }
}

fn codex_directory_exists(path: &Path, required: bool) -> std::io::Result<bool> {
    let entry = match std::fs::symlink_metadata(path) {
        Ok(entry) => entry,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let resolved = if entry.is_symlink() {
        std::fs::metadata(path)?
    } else {
        entry
    };
    if resolved.is_dir() {
        Ok(true)
    } else if !required {
        Ok(false)
    } else {
        Err(ErrorKind::NotADirectory.into())
    }
}

fn is_symlink_loop(error: &std::io::Error) -> bool {
    let eloop = if cfg!(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )) {
        40
    } else if cfg!(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    )) {
        62
    } else {
        return false;
    };
    error.raw_os_error() == Some(eloop)
}

/// A package or hook error, an invalid `targets.<host>` block (WLC016) or a host guard error
/// (WLC018, WLS015) withholds the host.
pub(super) fn withholds_target(diags: &[Diagnostic]) -> bool {
    withholds_host(diags)
        || diags.iter().any(|d| {
            d.is_error() && [&rules::WLC016, &rules::WLC018, &rules::WLS015].contains(&d.rule())
        })
}

/// Invalidate the old map before writing, and publish the new one after all member writes.
/// A `contained` host (one that carries hooks) never writes through a link (ADR-0027 D6).
fn write_target(
    target: &dyn Target,
    args: &Args,
    members: BTreeMap<PathBuf, Member>,
    omitted: Vec<SourceMapOmitted>,
    contained: bool,
) -> miette::Result<usize> {
    let relative_sidecar = sidecar_path(Path::new(""), target.id());
    let sidecar = args.out.join(&relative_sidecar);
    remove_sidecar(&sidecar)?;

    let target_dir = args.out.join(target.id());
    // A published host keeps its directory even when every file drops (e.g. all hooks withdrawn).
    if contained {
        containment::create_dirs(&args.out, Path::new(target.id()))?;
    } else {
        std::fs::create_dir_all(&target_dir)
            .into_diagnostic()
            .wrap_err_with(|| format!("creating {}", target_dir.display()))?;
    }
    let mut files = Vec::new();
    let count = members.len();
    for (path, member) in members {
        let bytes = member.bytes()?;
        if contained {
            containment::write(&target_dir, &path, &bytes, member.mode)?;
        } else {
            write_member(&target_dir, &path, &bytes, member.mode)?;
        }
        if args.sourcemap && !matches!(member.kind, MemberKind::LegacyAsset(_)) {
            files.push(SourceMapFile {
                path: filesystem_member_path(&path),
                fnv1a64: fnv1a64_hex(&bytes),
                sources: member.sources,
            });
        }
    }

    if args.sourcemap && count != 0 {
        let map = SourceMap {
            version: VERSION,
            files,
            omitted,
        };
        let json = map.to_json();
        if contained {
            containment::write(&args.out, &relative_sidecar, json.as_bytes(), 0o644)
        } else {
            write_file(&args.out, &relative_sidecar, json.as_bytes())
        }
        .wrap_err_with(|| format!("writing source map {}", sidecar.display()))?;
    }

    Ok(count)
}

/// A fresh output tree has no sidecar to invalidate.
fn remove_sidecar(path: &Path) -> miette::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(())
        },
        result => result
            .into_diagnostic()
            .wrap_err_with(|| format!("removing source map {}", path.display())),
    }
}

/// Resolve a flat project's parameters against `--param` up front, before target selection, so a
/// bad override fails first, exactly where it always has. Collections resolve per unit inside
/// [`compile_target`].
pub(crate) fn validate_flat_params(
    project: &Project,
    overrides: &[(String, String)],
) -> miette::Result<()> {
    if !project.is_collection() {
        unit_params(project.units()[0], overrides)?;
    }
    Ok(())
}

/// Retain the upfront flat-project error along with independent selected findings.
pub(super) fn validate_flat_compile_params(
    input: &mut CompileInput<'_>,
    targets: impl Iterator<Item = &'static dyn Target>,
) -> miette::Result<()> {
    if !input.project.is_collection() {
        match unit_params(input.project.units()[0], input.overrides) {
            Ok(values) => input.flat_params = Some(values),
            Err(error) => {
                let mut seen = BTreeSet::new();
                for target in targets.filter(|target| seen.insert(target.id())) {
                    let (findings, _) = selection_findings(input, target, true);
                    report(&findings);
                }
                return Err(error);
            },
        }
    }
    Ok(())
}

pub(super) type TargetLookup = fn(&capability::HostCapabilities) -> Option<&'static dyn Target>;

/// Pick the target backends to build: one explicit `--target`, or all project hosts.
///
/// With no explicit `--target`, an unknown id in the project's declared `supported` list is a hard
/// error — otherwise a typo (`claud-code`) would silently select zero targets and let a build /
/// preview / tokens run "succeed" having produced nothing. `lint` deliberately tolerates the same
/// typo (it reports it through the core `targets` lint) and so uses [`project_targets`] directly.
/// An artifact's own list is checked in both cases, since the typo would silently skip the artifact.
pub(super) fn select_targets(
    project: &Project,
    explicit: Option<&str>,
    lookup: TargetLookup,
) -> miette::Result<Vec<&'static dyn Target>> {
    let targets = if let Some(id) = explicit {
        let t = project
            .info
            .targets
            .host(id)
            .and_then(lookup)
            .ok_or_else(|| WeftError::unknown_target(id))?;
        vec![t]
    } else {
        if let Some(id) = unknown_id(&project.info.targets.supported) {
            return Err(WeftError::unknown_target(id).into());
        }
        declared_targets(project, lookup)
    };
    for unit in project.units() {
        for artifact in unit.artifacts() {
            if let Some(id) = unknown_id(&artifact.frontmatter.targets.supported) {
                return Err(WeftError::unknown_artifact_target(id, artifact).into());
            }
        }
    }
    Ok(targets)
}

fn unknown_id(supported: &[String]) -> Option<&str> {
    supported
        .iter()
        .map(String::as_str)
        .find(|id| capability::by_id(id).is_none())
}

/// Lint's dry run tolerates unknown hosts, which the core `targets` lint already reports.
pub(super) fn project_targets(project: &Project, lookup: TargetLookup) -> Vec<&'static dyn Target> {
    let mut targets = declared_targets(project, lookup);
    if project.is_collection() {
        targets.sort_unstable_by_key(|target| target.id());
        targets.dedup_by_key(|target| target.id());
    }
    targets
}

fn declared_targets(project: &Project, lookup: TargetLookup) -> Vec<&'static dyn Target> {
    lint::project_hosts(project)
        .into_iter()
        .filter_map(lookup)
        .collect()
}

/// Metadata shared by directory builds, host ZIPs, preview, source maps and embedded lint.
pub(super) struct Member {
    pub contents: Vec<u8>,
    pub sources: Vec<SourceEntry>,
    pub mode: u32,
    pub kind: MemberKind,
}

pub(super) enum MemberKind {
    Artifact,
    Companion { plugin: Option<String>, icon: bool },
    // Keep legacy inputs streaming for ZIPs and source-less in the sidecar.
    LegacyAsset(PathBuf),
}

impl Member {
    pub(super) fn asset(source: PathBuf, mode: u32) -> Self {
        Self {
            contents: Vec::new(),
            sources: Vec::new(),
            mode,
            kind: MemberKind::LegacyAsset(source),
        }
    }

    pub(super) fn bytes(&self) -> miette::Result<Cow<'_, [u8]>> {
        match &self.kind {
            MemberKind::LegacyAsset(path) => Ok(Cow::Owned(fs::read_bytes(path)?)),
            _ => Ok(Cow::Borrowed(&self.contents)),
        }
    }
}

/// The merge stage — deterministic concatenation + hard-byte enforcement.
///
/// This is the seventh pipeline stage and the only place that sees the *merged* bytes together
/// with core's budget data, so ADR-0005's hard-byte check lives here, not in core.
/// Each item carries its own `Option<Budget>` (copied from the resolved cell) and host id, so the
/// stage never re-enters the capability matrix.
///
/// Behavior:
/// 1. Specs with `merge == true` sharing a path concatenate with a single `\n` (byte-identical to
///    the v1 `merge()` join); plugin-tagged sections are grouped into per-plugin fences after the
///    untagged ones ([`join_sections`]). `merge == false` specs are last-wins on their path and
///    are never fenced.
/// 2. Output is normalized for determinism (C-DETERMINISM): `\r\n` → `\n` in contents, and `\`
///    → `/` in path keys, so the merged map is byte-identical regardless of authoring platform.
/// 3. *After* merging, each final path's hard-byte budget (`Bytes` + `Hard`) is checked against
///    the final size; an overflow yields a blocking error naming the host and warning of silent
///    truncation. The over-budget file is still produced — the check reports, it does not drop.
pub(super) fn merge_and_check(
    items: Vec<TaggedSpec>,
) -> (BTreeMap<PathBuf, Member>, Vec<Diagnostic>) {
    // Group on the normalized forward-slash path string so two specs that differ only in
    // separator style still merge into one entry. Insertion order is preserved within a path so
    // sections concatenate in emit order; the final BTreeMap re-sorts paths deterministically.
    let mut merged: BTreeMap<String, PendingFile> = BTreeMap::new();
    let mut path_meta: BTreeMap<String, (Option<Budget>, &'static str)> = BTreeMap::new();

    for TaggedSpec {
        spec,
        budget,
        host_id,
        source,
    } in items
    {
        let key = normalize_separators(&spec.relative_path);

        // All specs sharing a merged path come from the same (host, kind) cell, so they carry the
        // same budget; record the first non-None budget seen for this path for the byte check.
        path_meta
            .entry(key.clone())
            .and_modify(|meta| {
                if meta.0.is_none() {
                    *meta = (budget, host_id);
                }
            })
            .or_insert((budget, host_id));

        match merged.get_mut(&key) {
            Some(file) if spec.merge => {
                file.sections.push((spec.plugin, spec.contents));
                if let Some(source) = source {
                    file.sources.push(source);
                }
            },
            _ => {
                let file = PendingFile {
                    sections: vec![(spec.plugin, spec.contents)],
                    sources: source.into_iter().collect(),
                    merge: spec.merge,
                };
                merged.insert(key, file);
            },
        }
    }

    let mut diags = Vec::new();
    let out = merged
        .into_iter()
        .map(|(key, file)| {
            let (joined, sources) = file.finish();
            let contents = normalize_newlines(&joined);
            if let Some((Some(budget), host_id)) = path_meta.get(&key) {
                check_hard_bytes(budget, contents.len(), &key, host_id, &mut diags);
            }
            (
                PathBuf::from(key),
                Member {
                    contents: contents.into_bytes(),
                    sources,
                    mode: 0o644,
                    kind: MemberKind::Artifact,
                },
            )
        })
        .collect();

    (out, diags)
}

/// One output path while its sections are collected.
struct PendingFile {
    sections: Vec<(Option<String>, String)>,
    sources: Vec<SourceEntry>,
    merge: bool,
}

impl PendingFile {
    /// The joined text and its sources. Fences are added here, before the byte check, so they
    /// count against a host's cap; a non-merged file keeps its one (last-wins) section verbatim.
    fn finish(mut self) -> (String, Vec<SourceEntry>) {
        let text = if self.merge {
            join_sections(self.sections)
        } else {
            self.sections
                .pop()
                .map(|(_, text)| text)
                .unwrap_or_default()
        };
        (text, self.sources)
    }
}

/// Emit a blocking hard-byte diagnostic if a final merged file exceeds a `Bytes` + `Hard` budget.
/// `check_bytes` returns `None` for non-byte budgets, so soft/token budgets are silently skipped
/// here (they are enforced by core's lint on the rendered body instead).
pub(super) fn check_hard_bytes(
    budget: &Budget,
    final_len: usize,
    path: &str,
    host_id: &str,
    diags: &mut Vec<Diagnostic>,
) {
    if budget.unit != BudgetUnit::Bytes || budget.severity != BudgetSeverity::Hard {
        return;
    }
    let Some(violation) = budget.check_bytes(final_len) else {
        return;
    };
    diags.push(
        Diagnostic::error(
            &rules::WLB003,
            format!(
                "{path} is {} bytes — {} bytes over the {}-byte limit for host `{host_id}`, \
                 which truncates silently past {} bytes",
                violation.actual, violation.over_by, violation.limit, violation.limit
            ),
        )
        .with_help(format!(
            "trim the merged output: `{host_id}` silently truncates this file past {} bytes ({})",
            violation.limit, violation.source
        ))
        .with_location(path),
    );
}

/// Normalize a path to a forward-slash string (C-DETERMINISM): emitted keys are `/`-separated
/// regardless of host OS, so the merged map is byte-identical across platforms.
pub(crate) fn normalize_separators(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Join the actual filesystem components, including literal Unix backslashes.
pub(super) fn filesystem_member_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            std::path::Component::CurDir => None,
            _ => Some(component.as_os_str().to_string_lossy()),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Normalize line endings to `\n` (C-DETERMINISM): a CRLF-bearing body emits with LF only, so
/// output does not depend on the authoring platform.
fn normalize_newlines(contents: &str) -> String {
    contents.replace("\r\n", "\n")
}

/// `merge_and_check`: deterministic merge + hard-byte enforcement.
///
/// Inline because the CLI is a binary-only crate.
#[cfg(test)]
mod tests {
    use super::{TaggedSpec, merge_and_check};
    use std::path::{Path, PathBuf};
    use weaft_core::diag::Diagnostic;
    use weaft_core::pipeline::emit::EmittedSpec;
    use weaft_hosts::budget::{Budget, BudgetSeverity, BudgetUnit};
    use weaft_hosts::sourcemap::SourceEntry;

    /// The one concrete hard-byte cell ADR-0005 requires: Codex's merged `AGENTS.md` silently
    /// truncates past ~32 KiB. Attached to a merged item, it drives the `merge_and_check` byte
    /// check (this is the exact `Budget` the codex Instruction cell carries).
    fn codex_hard_byte_budget() -> Budget {
        Budget {
            limit: 32_768,
            unit: BudgetUnit::Bytes,
            severity: BudgetSeverity::Hard,
            source: "Codex AGENTS.md ~32 KiB cap (ADR-0005)",
        }
    }

    /// Build one merge input: a spec at `path` with `contents` and `merge=true`, tagged with an
    /// optional budget and the host id used in any overflow diagnostic.
    fn item(
        path: &str,
        contents: &str,
        budget: Option<Budget>,
        host_id: &'static str,
    ) -> TaggedSpec {
        TaggedSpec {
            spec: EmittedSpec {
                relative_path: PathBuf::from(path),
                contents: contents.to_string(),
                merge: true,
                plugin: None,
            },
            budget,
            host_id,
            source: Some(SourceEntry {
                artifact: "demo".to_owned(),
                kind: "instruction".to_owned(),
                source_path: "instructions/demo.md".to_owned(),
            }),
        }
    }

    /// A non-merging (standalone) spec — for paths that never concatenate.
    fn standalone(
        path: &str,
        contents: &str,
        budget: Option<Budget>,
        host_id: &'static str,
    ) -> TaggedSpec {
        let mut tagged = item(path, contents, budget, host_id);
        tagged.spec.merge = false;
        tagged
    }

    /// A merged section tagged with `plugin`.
    fn tagged(
        path: &str,
        contents: &str,
        plugin: &str,
        budget: Option<Budget>,
        host_id: &'static str,
    ) -> TaggedSpec {
        let mut tagged = item(path, contents, budget, host_id);
        tagged.spec.plugin = Some(plugin.to_owned());
        tagged
    }

    #[test]
    fn fences_count_against_codex_cap() {
        // Plugin `p` adds 61 + 2 × 1 = 63 fence bytes around a section ending in a newline.
        let fits = format!("{}\n", "a".repeat(32_704));
        let (merged, diags) = merge_and_check(vec![tagged(
            "AGENTS.md",
            &fits,
            "p",
            Some(codex_hard_byte_budget()),
            "codex",
        )]);
        assert_eq!(merged[Path::new("AGENTS.md")].contents.len(), 32_768);
        assert!(diags.iter().all(|d| !d.is_error()), "got: {diags:?}");

        let over = format!("{}\n", "a".repeat(32_705));
        let (_, diags) = merge_and_check(vec![tagged(
            "AGENTS.md",
            &over,
            "p",
            Some(codex_hard_byte_budget()),
            "codex",
        )]);
        let errors: Vec<&Diagnostic> = diags.iter().filter(|d| d.is_error()).collect();
        assert_eq!(errors.len(), 1, "got: {diags:?}");
        assert!(
            errors[0].message.contains("1 bytes over"),
            "over by exactly one byte; got: {}",
            errors[0].message
        );

        let (_, diags) = merge_and_check(vec![item(
            "AGENTS.md",
            &over,
            Some(codex_hard_byte_budget()),
            "codex",
        )]);
        assert!(
            diags.iter().all(|d| !d.is_error()),
            "the same section untagged carries no fence; got: {diags:?}"
        );
    }

    #[test]
    fn standalone_plugin_files_are_never_fenced() {
        let mut spec = standalone("skills/s/SKILL.md", "body\n", None, "claude-code");
        spec.spec.plugin = Some("alpha".to_owned());
        let (merged, _) = merge_and_check(vec![spec]);
        assert_eq!(merged[Path::new("skills/s/SKILL.md")].contents, b"body\n");
    }

    #[test]
    fn two_merge_sections_join_with_a_single_newline() {
        // Two `merge=true` specs sharing `AGENTS.md` must concatenate into one entry, joined by a
        // single `\n` — byte-identical to the v1 `merge()` behavior (push(b'\n') between sections).
        let items = vec![
            item("AGENTS.md", "first section", None, "agents-md"),
            item("AGENTS.md", "second section", None, "agents-md"),
        ];

        let (merged, diags) = merge_and_check(items);

        let body = merged
            .get(Path::new("AGENTS.md"))
            .expect("the two sections must merge into one AGENTS.md entry");
        assert_eq!(
            std::str::from_utf8(&body.contents).expect("merged AGENTS.md is utf-8"),
            "first section\nsecond section",
            "merged sections must join with exactly one newline (v1 merge parity)",
        );
        assert_eq!(
            merged.len(),
            1,
            "both sections share one path, so exactly one merged file results",
        );
        assert!(
            diags.iter().all(|d| !d.is_error()),
            "a small merged file must produce no error diagnostics",
        );
    }

    #[test]
    fn codex_instruction_over_32kib_is_a_blocking_error_naming_the_host() {
        // A codex Instruction merged `AGENTS.md` whose final contents exceed the
        // 32_768-byte hard cap must yield a BLOCKING error diagnostic even without `--strict`
        // (the cell's budget is Hard). The message must name `codex` and mention silent
        // truncation. Author the fixture with a 40_000-byte body (> 32_768) through the codex
        // Instruction cell's byte budget.
        let big_body = "x".repeat(40_000);
        let items = vec![item(
            "AGENTS.md",
            &big_body,
            Some(codex_hard_byte_budget()),
            "codex",
        )];

        let (merged, diags) = merge_and_check(items);

        // The merged file is still produced (the byte check reports, it does not drop the file).
        let body = merged
            .get(Path::new("AGENTS.md"))
            .expect("the oversized instruction file is still merged (the check only reports)");
        assert_eq!(
            body.contents.len(),
            40_000,
            "the final merged size is the body length the byte budget is checked against",
        );

        let errors: Vec<&Diagnostic> = diags.iter().filter(|d| d.is_error()).collect();
        assert_eq!(
            errors.len(),
            1,
            "an over-budget hard-byte file must yield exactly one blocking error, got: {diags:?}",
        );
        let err = errors[0];
        // Blocking without --strict: it is an Error-severity diagnostic (Hard budget always bites).
        assert!(
            err.is_error(),
            "a Hard byte overflow must be an error even without --strict",
        );

        // The message must name the host and mention silent truncation (ADR-0005 wording).
        let haystack = format!(
            "{} {}",
            err.message,
            err.help.as_deref().unwrap_or_default()
        );
        assert!(
            haystack.contains("codex"),
            "the byte-overflow diagnostic must name the host `codex`; got: {haystack:?}",
        );
        assert!(
            haystack.to_lowercase().contains("truncat"),
            "the diagnostic must mention silent truncation; got: {haystack:?}",
        );
    }

    #[test]
    fn merged_file_under_the_hard_budget_yields_no_error() {
        // A codex Instruction merged file comfortably under 32_768 bytes must produce no error —
        // the hard-byte check fires only on overflow (boundary symmetry with the overflow test).
        let small_body = "x".repeat(1_024);
        let items = vec![item(
            "AGENTS.md",
            &small_body,
            Some(codex_hard_byte_budget()),
            "codex",
        )];

        let (merged, diags) = merge_and_check(items);

        assert!(
            merged.contains_key(Path::new("AGENTS.md")),
            "the under-budget file must still be emitted",
        );
        assert!(
            diags.iter().all(|d| !d.is_error()),
            "a file under the hard byte budget must produce no error, got: {diags:?}",
        );
    }

    #[test]
    fn two_codex_sections_overflow_only_on_their_combined_size() {
        // The byte check applies to the FINAL merged size, not per-section: two codex sections that
        // are each under the cap but together exceed it must still trip the hard-byte error. This
        // pins that `check_bytes` runs AFTER merging (ADR-0001 ordering), not before.
        let half = "x".repeat(20_000); // 20_000 each, 40_000 + 1 newline joined > 32_768
        let items = vec![
            item("AGENTS.md", &half, Some(codex_hard_byte_budget()), "codex"),
            item("AGENTS.md", &half, Some(codex_hard_byte_budget()), "codex"),
        ];

        let (_merged, diags) = merge_and_check(items);

        assert_eq!(
            diags.iter().filter(|d| d.is_error()).count(),
            1,
            "the combined merged size (~40 KiB) must trip exactly one hard-byte error",
        );
    }

    #[test]
    fn crlf_contents_normalize_to_lf_in_the_merged_output() {
        // C-DETERMINISM: `merge_and_check` normalizes line endings to `\n` in the final output, so
        // a CRLF-bearing body emits with LF only (determinism regardless of authoring platform).
        let items = vec![standalone(
            "skills/demo/SKILL.md",
            "line one\r\nline two\r\n",
            None,
            "claude-code",
        )];

        let (merged, _diags) = merge_and_check(items);

        let body = merged
            .get(Path::new("skills/demo/SKILL.md"))
            .expect("the standalone file must be present in the merged map");
        let text = std::str::from_utf8(&body.contents).expect("merged file is utf-8");
        assert!(
            !text.contains('\r'),
            "merge_and_check must normalize CRLF to LF; got carriage returns in: {text:?}",
        );
        assert_eq!(
            text, "line one\nline two\n",
            "CRLF must become LF byte-for-byte in the emitted output",
        );
    }

    #[test]
    fn path_separators_are_normalized_to_forward_slashes() {
        // C-DETERMINISM: emitted path keys use `/` separators regardless of host OS, so the merged
        // map is byte-identical across platforms. A spec authored with a nested path must key on
        // forward slashes in the returned map.
        let items = vec![standalone(
            "skills/demo/SKILL.md",
            "body",
            None,
            "claude-code",
        )];

        let (merged, _diags) = merge_and_check(items);

        let key_displays: Vec<String> = merged
            .keys()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect();
        assert!(
            key_displays.iter().any(|k| k == "skills/demo/SKILL.md"),
            "merged path keys must use forward slashes; got: {key_displays:?}",
        );
    }
}

/// Asset placement follows the matrix skill layout, not a hardcoded `skills/<name>/`.
///
/// `copy_assets` itself does filesystem I/O, but the bug it had was purely in *where* it computed
/// the destination — so these tests pin the extracted [`super::skill_asset_dir`] path computation
/// directly. Before the fix every host's assets went to `skills/<name>/`; codex's `SKILL.md` lives
/// at `.agents/skills/<name>/SKILL.md`, so its assets were landing in the wrong directory.
#[cfg(test)]
mod asset_path_tests {
    use super::super::pipeline::skill_asset_dir;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use weaft_core::ir::{Artifact, ArtifactMeta, Targets};
    use weaft_core::pipeline::resolve::{Scope, resolve};
    use weaft_hosts::capability;
    use weaft_hosts::kind::ArtifactKind;

    fn skill(name: &str) -> Artifact {
        Artifact {
            kind: ArtifactKind::Skill,
            frontmatter: ArtifactMeta {
                name: name.to_string(),
                description: "d".to_string(),
                targets: Targets::default(),
                when: None,
                kind_override: None,
                fields: BTreeMap::new(),
            },
            body: String::new(),
            source_path: PathBuf::from(format!("skills/{name}.md")),
        }
    }

    #[test]
    fn claude_assets_land_in_the_skill_md_parent_dir() {
        let host = capability::by_id("claude-code").expect("claude-code host");
        let resolved = resolve(&skill("safe-deleter"), host, Scope::Project);
        assert_eq!(
            skill_asset_dir(&resolved, "safe-deleter"),
            Path::new("skills/safe-deleter"),
            "claude assets must sit beside SKILL.md in `skills/<name>/`",
        );
    }

    #[test]
    fn codex_assets_follow_the_agents_skills_layout_not_a_hardcoded_skills_dir() {
        // Codex's SKILL.md is at `.agents/skills/<name>/SKILL.md`, so its
        // assets must follow into `.agents/skills/<name>/` — not the pre-fix hardcoded
        // `skills/<name>/` that applied claude's layout to every host.
        let host = capability::by_id("codex").expect("codex host");
        let resolved = resolve(&skill("safe-deleter"), host, Scope::Project);
        assert_eq!(
            skill_asset_dir(&resolved, "safe-deleter"),
            Path::new(".agents/skills/safe-deleter"),
            "codex assets must follow the `.agents/skills/<name>/` matrix layout",
        );
    }
}

#[cfg(test)]
mod codex_manifest_staging_tests {
    use super::*;

    #[test]
    fn clean_codex_stage_rejects_competing_root_manifest_members() {
        let member = || Member {
            contents: b"{}".to_vec(),
            sources: Vec::new(),
            mode: 0o644,
            kind: MemberKind::Artifact,
        };
        let mut members = BTreeMap::from([
            (
                PathBuf::from("plugins/review/.codex-plugin/plugin.json"),
                member(),
            ),
            (
                PathBuf::from("plugins/review/skills/review/SKILL.md"),
                member(),
            ),
        ]);
        let inspection = inspect_codex_package_manifests(&members, None);
        assert!(inspection.errors.is_empty());
        assert!(inspection.conflicts.is_empty());
        for competing in [
            "plugins/review/plugin.json",
            "plugins/review/plugin.json/nested",
        ] {
            members.insert(PathBuf::from(competing), member());
            let inspection = inspect_codex_package_manifests(&members, None);
            assert!(inspection.errors.is_empty());
            let findings = inspection.conflicts;
            assert_eq!(findings.len(), 1, "{competing}: {findings:?}");
            assert_eq!(findings[0].severity, weaft_core::diag::Severity::Error);
            assert!(findings[0].message.contains("plugins/review/plugin.json"));
            members.remove(Path::new(competing));
        }
    }
}
