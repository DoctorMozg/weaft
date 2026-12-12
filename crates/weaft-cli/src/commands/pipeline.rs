//! The per-target compile driver shared by `build`, `preview` and `lint`.

use super::build::normalize_separators;
use miette::{IntoDiagnostic, WrapErr};
use std::collections::BTreeMap;
use std::path::Path;
use weaft_core::compile::{self, RenderCtx};
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Artifact, Project};
use weaft_core::params::ParamValues;
use weaft_core::pipeline::emit::EmittedSpec;
use weaft_core::pipeline::map::map_fields;
use weaft_core::pipeline::resolve::resolve;
use weaft_hosts::budget::Budget;
use weaft_hosts::capability::Disposition;
use weaft_hosts::rules;
use weaft_hosts::sourcemap::SourceEntry;
use weaft_targets::{ArtifactEmission, Target, serialize};

/// An emitted spec with its source and the budget assigned to its output path.
pub(crate) struct TaggedSpec {
    pub(super) spec: EmittedSpec,
    pub(super) budget: Option<Budget>,
    pub(super) host_id: &'static str,
    pub(super) source: SourceEntry,
}

/// The generic v2 pipeline driver: drive resolve → render → map → serialize → emit over every
/// artifact for one target (ADR-0001).
///
/// For each artifact the project compiles for this host:
/// - `resolve` decides the disposition. A `Drop` raises one warning naming the artifact and the
///   host (the matrix-driven drop that replaces v1's hardcoded backend skips) and emits no file.
/// - `Native`/`Fold` flow through `render` (core) → `map_fields` (core, with the host's transform
///   set) → `serialize::frame` (targets) → `Target::emit_artifact` (targets, path from the matrix
///   layout). Each emitted file is tagged with its cell's budget + host id for the byte check.
///
/// After the per-artifact loop the host's `post_emit` seam runs over the file list; the returned
/// [`TaggedSpec`]s are then merged and byte-checked by [`merge_and_check`] in `run`.
pub fn compile_target(
    project: &Project,
    target: &dyn Target,
    params: &ParamValues,
) -> miette::Result<(Vec<TaggedSpec>, Vec<Diagnostic>)> {
    let host = target.capabilities();
    let mut files = Vec::new();
    let mut diags: Vec<Diagnostic> = Vec::new();
    // Budget + host id keyed by normalized emit path: path-scoped metadata that survives any
    // reordering `post_emit` might do, mirroring how `merge_and_check` keys budgets by path.
    let mut path_meta: BTreeMap<String, (Option<Budget>, &'static str)> = BTreeMap::new();

    for artifact in &project.artifacts {
        if !artifact.frontmatter.targets.supports(target.id()) {
            continue;
        }
        let resolved = resolve(artifact, host);
        if resolved.disposition == Disposition::Drop {
            diags.push(drop_warning(artifact, host.id));
            continue;
        }

        let ctx = RenderCtx {
            project: &project.info,
            host,
            params,
            project_root: &project.root,
            source_dir: &project.root,
            plugin: None,
        };
        let body = compile::render(artifact, &ctx)?;
        let mapped = map_fields(&resolved, artifact, target.field_transforms());
        let framed = serialize::frame(resolved.cell.format, &mapped, &body);
        let file = target.emit_artifact(&resolved, &artifact.frontmatter.name, framed);

        let key = normalize_separators(&file.relative_path);
        path_meta
            .entry(key)
            .or_insert((resolved.cell.budget, host.id));
        files.push(ArtifactEmission {
            file,
            source: source_entry(artifact, &project.root)?,
        });
    }

    target.post_emit(&mut files);

    let tagged = files
        .into_iter()
        .map(|ArtifactEmission { file, source }| {
            let key = normalize_separators(&file.relative_path);
            let (budget, host_id) = path_meta.get(&key).copied().unwrap_or((None, ""));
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
                },
                budget,
                host_id,
                source,
            }
        })
        .collect();

    Ok((tagged, diags))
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
