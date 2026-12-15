//! The per-target compile driver shared by `build`, `preview` and `lint`.

use super::build::{MergedFile, merge_and_check, normalize_separators};
use super::gate::GateEntry;
use super::plugin_filter::PluginFilter;
use miette::{IntoDiagnostic, WrapErr, bail};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weaft_core::compile::{self, RenderCtx};
use weaft_core::diag::Diagnostic;
use weaft_core::fs;
use weaft_core::ir::{Artifact, Project, Unit};
use weaft_core::lint;
use weaft_core::params::{self, ParamValues};
use weaft_core::pipeline::emit::{EmittedSpec, output_path};
use weaft_core::pipeline::map::map_fields;
use weaft_core::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use weaft_core::plugin::diags;
use weaft_hosts::budget::Budget;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{self, Rule};
use weaft_hosts::sourcemap::SourceEntry;
use weaft_targets::{ArtifactEmission, InlineArtifact, Target};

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
pub(crate) const COMPILE_OWNED: &[&Rule] = &[
    &rules::WLC001,
    &rules::WLP001,
    &rules::WLP004,
    &rules::WLP014,
];

/// What one compile needs besides the target: the project, parsed `--param` overrides, whether
/// `--target` was passed explicitly, and the active `--plugin` filter.
pub(crate) struct CompileInput<'a> {
    pub project: &'a Project,
    pub overrides: &'a [(String, String)],
    pub explicit_target: bool,
    pub filter: &'a PluginFilter,
}

/// One planned skill-asset copy: `dest` is relative to `dist/<host>/`.
#[derive(Debug, Clone)]
pub(crate) struct AssetCopy {
    pub plugin: Option<String>,
    pub source: PathBuf,
    pub dest: PathBuf,
}

/// One target's compile result: the emitted specs, planned asset copies, package metadata inputs,
/// gate inventory and diagnostics.
pub(crate) struct CompileOutput {
    pub is_collection: bool,
    pub host: &'static HostCapabilities,
    pub specs: Vec<TaggedSpec>,
    pub diags: Vec<Diagnostic>,
    pub assets: Vec<AssetCopy>,
    pub inline: BTreeMap<String, Vec<InlineArtifact>>,
    pub package_paths: BTreeMap<String, Vec<PathBuf>>,
    pub unrendered: Vec<(Option<String>, PathBuf)>,
    pub entries: Vec<GateEntry>,
}

/// The generic v2 pipeline driver: drive resolve → render → map → serialize → emit over every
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
struct TargetAcc {
    inventory: Option<weaft_core::operations::Inventory>,
    zip: bool,
    files: Vec<ArtifactEmission>,
    diags: Vec<Diagnostic>,
    assets: Vec<AssetCopy>,
    inline: BTreeMap<String, Vec<InlineArtifact>>,
    package_paths: BTreeMap<String, Vec<PathBuf>>,
    unrendered: Vec<(Option<String>, PathBuf)>,
    entries: Vec<GateEntry>,
    // Budget + host id keyed by normalized emit path: path-scoped metadata that survives any
    // reordering `post_emit` might do, mirroring how `merge_and_check` keys budgets by path.
    path_meta: BTreeMap<String, (Option<Budget>, &'static str)>,
}

pub(crate) fn compile_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> miette::Result<CompileOutput> {
    compile(input, target, false)
}

pub(super) fn compile_zip_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> miette::Result<CompileOutput> {
    compile(input, target, true)
}

fn compile(
    input: &CompileInput<'_>,
    target: &dyn Target,
    zip: bool,
) -> miette::Result<CompileOutput> {
    let mut acc = TargetAcc {
        inventory: Some(weaft_core::operations::Inventory::new(
            input.project,
            target.capabilities(),
        )?),
        zip,
        ..TargetAcc::default()
    };

    for unit in input.project.units() {
        compile_unit(input, unit, target, &mut acc)?;
    }

    append_roles(input, target, &mut acc)?;
    target.post_emit(&mut acc.files);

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

    let mut out = CompileOutput {
        is_collection: input.project.is_collection(),
        host: target.capabilities(),
        specs,
        diags: acc.diags,
        assets: acc.assets,
        inline: acc.inline,
        package_paths: acc.package_paths,
        unrendered: acc.unrendered,
        entries: acc.entries,
    };
    if input.project.is_collection() {
        super::package::package_stage(input, target, &mut out);
    }
    Ok(out)
}

/// Compile one unit's artifacts for `target`: skip narrowed plugin hosts (warning `WLP012` on
/// `--target`), plan asset copies for every `writes_file()` skill (including excluded plugins for
/// the gate), skip non-merged artifacts of excluded plugins without rendering, and resolve
/// parameters lazily only when the unit renders at least one artifact on this host.
fn compile_unit(
    input: &CompileInput<'_>,
    unit: Unit<'_>,
    target: &dyn Target,
    acc: &mut TargetAcc,
) -> miette::Result<()> {
    let host = target.capabilities();
    if let Some(plugin) = unit.plugin_name() {
        if !lint::unit_hosts(unit).iter().any(|h| h.id == host.id) {
            if input.explicit_target {
                acc.diags.push(target_skipped(plugin, host.id));
            }
            return Ok(());
        }
    }
    let mut unit_assets = (host.supports_assets && !acc.zip)
        .then(|| fs::list_assets(unit.source_dir()))
        .transpose()?;
    let scope = Scope::for_unit(unit);
    let included = input.filter.includes(unit.plugin_name());
    let mut params: Option<ParamValues> = None;
    for artifact in unit.artifacts() {
        if !artifact.frontmatter.targets.supports(target.id()) {
            continue;
        }
        let resolved = resolve(artifact, host, scope);
        validate_zip_layout_name(acc.zip, artifact, &resolved)?;
        acc.entries.push(GateEntry {
            plugin: unit.plugin_name().map(str::to_owned),
            kind: artifact.kind,
            name: artifact.frontmatter.name.clone(),
            placement: resolved.placement,
        });
        if host.supports_assets && artifact.kind == ArtifactKind::Skill && resolved.writes_file() {
            let assets = match &unit_assets {
                Some(assets) => assets,
                None => unit_assets.insert(fs::list_assets_strict(unit.source_dir())?),
            };
            plan_skill_assets(&resolved, &artifact.frontmatter.name, assets, acc);
        }
        if let Some(diag) = placement_warning(unit, artifact, host, &resolved)? {
            acc.diags.push(diag);
        }
        let should_render = match resolved.placement {
            Placement::Inline => included && unit.plugin_name().is_some(),
            Placement::Package | Placement::Project => included || resolved.layout.merge,
            Placement::Drop | Placement::Pending => false,
        };
        if !should_render {
            // Every `post_emit` is a no-op today; a host that overrides it must render excluded
            // units too so the gate sees its post-emit paths.
            if !included && resolved.writes_file() {
                acc.unrendered.push((
                    resolved.plugin.map(str::to_owned),
                    output_path(&resolved, &artifact.frontmatter.name),
                ));
            }
            continue;
        }
        target.validate_artifact(artifact)?;
        let resolved_params = match &params {
            Some(p) => p,
            None => params.insert(unit_params(unit, input.overrides)?),
        };
        let ctx = RenderCtx::for_unit(unit, host, resolved_params);
        acc.render_artifact(artifact, &resolved, &ctx, target)?;
    }
    Ok(())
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

impl TargetAcc {
    fn render_artifact(
        &mut self,
        artifact: &Artifact,
        resolved: &Resolved<'_>,
        ctx: &RenderCtx<'_>,
        target: &dyn Target,
    ) -> miette::Result<()> {
        let body = compile::render_with_inventory(artifact, ctx, self.inventory.as_ref())?;
        let mut mapped = map_fields(resolved, artifact, target.field_transforms());
        if let Some(profile) = weaft_core::profiles::resolve(artifact, ctx.project, ctx.host)
            .map_err(|e| miette::miette!("{e}"))?
        {
            profile.apply(&mut mapped, ctx.host);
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
            return Ok(());
        }

        let framed = target.frame_artifact(resolved, mapped, &body);
        let file = target.emit_artifact(resolved, &artifact.frontmatter.name, framed);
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
            .or_insert((resolved.cell.budget, target.capabilities().id));
        self.files.push(ArtifactEmission {
            file,
            source: source_entry(artifact, ctx.project_root)?,
        });
        Ok(())
    }
}

fn placement_warning(
    unit: Unit<'_>,
    artifact: &Artifact,
    host: &HostCapabilities,
    resolved: &Resolved<'_>,
) -> miette::Result<Option<Diagnostic>> {
    let diag = match resolved.placement {
        Placement::Drop => Some(drop_warning(artifact, host.id).with_plugin(unit.plugin_name())),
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
        Placement::Project | Placement::Package | Placement::Inline => None,
    };
    Ok(diag)
}

fn plan_skill_assets(
    resolved: &Resolved<'_>,
    name: &str,
    unit_assets: &[fs::Asset],
    acc: &mut TargetAcc,
) {
    let skill_dir = skill_asset_dir(resolved, name);
    for asset in unit_assets {
        acc.assets.push(AssetCopy {
            plugin: resolved.plugin.map(str::to_owned),
            source: asset.absolute.clone(),
            dest: skill_dir.join(&asset.relative),
        });
    }
}

/// The directory a skill's bundled assets land in, relative to `dist/<host>/`: the parent of its
/// emitted `SKILL.md` path from [`output_path`].
pub(super) fn skill_asset_dir(resolved: &Resolved<'_>, name: &str) -> PathBuf {
    output_path(resolved, name)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// The one post-compile boundary shared by `build`, `preview` and `lint`: run the collision gate
/// in package mode on the full inventory, merge specs (keeping merged files full), and filter
/// diagnostics to the active [`PluginFilter`].
pub(crate) fn finish_target(
    out: CompileOutput,
    filter: &PluginFilter,
) -> (BTreeMap<PathBuf, MergedFile>, Vec<Diagnostic>) {
    let gate_diags = if out.is_collection {
        super::gate::check(&out)
    } else {
        Vec::new()
    };
    let (merged, merge_diags) = merge_and_check(out.specs);
    let diags = gate_diags
        .into_iter()
        .chain(out.diags)
        .chain(merge_diags)
        .filter(|d| filter.keeps(d))
        .collect();
    (merged, diags)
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
pub(super) fn source_entry(
    artifact: &Artifact,
    project_root: &Path,
) -> miette::Result<SourceEntry> {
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
        source_path: normalize_separators(relative),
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

fn append_roles(
    input: &CompileInput<'_>,
    target: &dyn Target,
    acc: &mut TargetAcc,
) -> miette::Result<()> {
    if let Some(inv) = &acc.inventory {
        let host = target.capabilities();
        for emission in super::portable_roles::render(input, target, inv)? {
            let file = &emission.file;
            if let Some(plugin) = &file.plugin {
                let Some(paths) = acc.package_paths.get_mut(plugin) else {
                    bail!(
                        "Codex role {} requires a package for plugin {plugin}",
                        file.relative_path.display()
                    );
                };
                paths.push(file.relative_path.clone());
            }
            acc.path_meta.insert(
                normalize_separators(&file.relative_path),
                (host.kinds.get(ArtifactKind::Subagent).budget, host.id),
            );
            acc.files.push(emission);
        }
        acc.diags.extend(inv.take_warnings());
    }
    Ok(())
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

    fn info(parameters: BTreeMap<String, Parameter>) -> ProjectInfo {
        ProjectInfo {
            name: "fx".into(),
            version: "0.1.0".into(),
            description: String::new(),
            meta: Default::default(),
            targets: Targets::default(),
            parameters,
            model_profiles: BTreeMap::new(),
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
        };
        let project = Project {
            info: info(BTreeMap::new()),
            artifacts: Vec::new(),
            root: PathBuf::from("/r"),
            collection: Some(Collection {
                plugins_dir: PathBuf::from("/r/plugins"),
                marketplace: None,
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
            assets: Vec::new(),
            inline: BTreeMap::new(),
            package_paths: BTreeMap::new(),
            unrendered: Vec::new(),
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
        let input = super::CompileInput {
            project: &project,
            overrides: &[],
            explicit_target: false,
            filter: &filter,
        };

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
