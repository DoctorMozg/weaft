//! Everything a compile emits or plans to emit for one host.

use crate::compile::merge::TaggedSpec;
use crate::compile::output::{AssetCopy, Companion, CompileOutput, GateEntry, Unrendered};
use crate::paths::normalize_separators;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::emit::EmittedSpec;
use weaft_core::pipeline::resolve::{Placement, Resolved};
use weaft_hosts::budget::Budget;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::sourcemap::{SourceEntry, SourceMapOmitted};
use weaft_targets::{ArtifactEmission, EmittedFile, InlineArtifact};

#[derive(Default)]
pub(crate) struct Emissions {
    files: Vec<ArtifactEmission>,
    // Budget + host id keyed by normalized emit path, mirroring how `merge_and_check` keys budgets.
    path_meta: BTreeMap<String, (Option<Budget>, &'static str)>,
    assets: Vec<AssetCopy>,
    inline: BTreeMap<String, Vec<InlineArtifact>>,
    package_paths: BTreeMap<String, Vec<PathBuf>>,
    unrendered: Vec<Unrendered>,
    companions: Vec<Companion>,
    omitted: Vec<SourceMapOmitted>,
    incomplete_companion_roots: Vec<String>,
    entries: Vec<GateEntry>,
    emitted_roles: BTreeSet<PathBuf>,
}

impl Emissions {
    /// Record a file the host will write. The first file at a path decides its budget.
    pub(crate) fn push_emitted(
        &mut self,
        resolved: &Resolved<'_>,
        file: EmittedFile,
        source: SourceEntry,
    ) {
        if resolved.placement == Placement::Package {
            if let Some(plugin) = resolved.plugin {
                self.add_package_path(plugin, file.relative_path.clone());
            }
        }
        let key = normalize_separators(&file.relative_path);
        self.path_meta
            .entry(key)
            .or_insert((resolved.cell.budget, resolved.host_id));
        self.files.push(ArtifactEmission { file, source });
    }

    pub(crate) fn push_inline(&mut self, plugin: &str, artifact: InlineArtifact) {
        self.inline
            .entry(plugin.to_owned())
            .or_default()
            .push(artifact);
    }

    pub(crate) fn add_package_path(&mut self, plugin: &str, path: PathBuf) {
        self.package_paths
            .entry(plugin.to_owned())
            .or_default()
            .push(path);
    }

    pub(crate) fn push_entry(&mut self, entry: GateEntry) {
        self.entries.push(entry);
    }

    pub(crate) fn push_assets(&mut self, assets: impl IntoIterator<Item = AssetCopy>) {
        self.assets.extend(assets);
    }

    pub(crate) fn push_unrendered(&mut self, unrendered: Unrendered) {
        self.unrendered.push(unrendered);
    }

    pub(crate) fn push_companion(&mut self, companion: Companion) {
        self.companions.push(companion);
    }

    /// Plan a companion the package ships, and register its path under the plugin that owns it.
    pub(crate) fn push_package_companion(&mut self, companion: Companion) {
        if let Some(plugin) = &companion.plugin {
            self.add_package_path(plugin, companion.path.clone());
        }
        self.companions.push(companion);
    }

    pub(crate) fn push_omitted(&mut self, omitted: SourceMapOmitted) {
        self.omitted.push(omitted);
    }

    pub(crate) fn mark_companion_root_incomplete(&mut self, root: String) {
        self.incomplete_companion_roots.push(root);
    }

    pub(crate) fn mark_role_emitted(&mut self, source_path: PathBuf) {
        self.emitted_roles.insert(source_path);
    }

    pub(crate) fn role_emitted(&self, source_path: &Path) -> bool {
        self.emitted_roles.contains(source_path)
    }

    /// Whether `plugin` has an emitted file, an inline artifact or a companion to publish under.
    pub(crate) fn has_package(&self, plugin: &str) -> bool {
        self.package_paths.contains_key(plugin) || self.inline.contains_key(plugin)
    }

    pub(crate) fn has_package_files(&self, plugin: &str) -> bool {
        self.package_paths.contains_key(plugin)
    }

    pub(crate) fn has_packaged_skill(&self, plugin: &str, source: &str) -> bool {
        self.package_paths.get(plugin).is_some_and(|paths| {
            self.files.iter().any(|emission| {
                emission.source.kind == ArtifactKind::Skill.serde_name()
                    && emission.source.source_path == source
                    && paths.contains(&emission.file.relative_path)
            })
        })
    }

    /// Drop package paths no emitted file or rendered companion backs, and plugins left empty.
    pub(crate) fn retain_emitted_package_paths(&mut self) {
        let emitted_paths: BTreeSet<_> = self
            .files
            .iter()
            .map(|emission| emission.file.relative_path.as_path())
            .chain(
                self.companions
                    .iter()
                    .filter(|companion| {
                        companion.bytes.is_some() || companion.stream_source.is_some()
                    })
                    .map(|companion| companion.path.as_path()),
            )
            .collect();
        self.package_paths.retain(|_, paths| {
            paths.retain(|path| emitted_paths.contains(path.as_path()));
            !paths.is_empty()
        });
    }

    /// Tag each file with its budget and assemble the host's output.
    pub(crate) fn into_output(
        self,
        is_collection: bool,
        host: &'static HostCapabilities,
        diags: Vec<Diagnostic>,
        dependency_role_diags: Vec<Diagnostic>,
    ) -> CompileOutput {
        let specs = self
            .files
            .into_iter()
            .map(|ArtifactEmission { file, source }| {
                let key = normalize_separators(&file.relative_path);
                let (budget, host_id) = self.path_meta.get(&key).copied().unwrap_or((None, ""));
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

        let mut omitted = self.omitted;
        omitted.sort_by(|a, b| (&a.path, &a.source_path).cmp(&(&b.path, &b.source_path)));
        CompileOutput {
            is_collection,
            host,
            specs,
            diags,
            dependency_role_diags,
            assets: self.assets,
            inline: self.inline,
            package_paths: self.package_paths,
            unrendered: self.unrendered,
            companions: self.companions,
            omitted,
            incomplete_companion_roots: self.incomplete_companion_roots,
            entries: self.entries,
        }
    }
}
