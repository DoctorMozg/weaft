//! Where templates load from, and the checks a loaded file must pass.

use super::context::RenderCtx;
use super::error::{RawVariantInclude, raw_variant_error, render_error, variant_label};
use crate::companions::{RejectedCompanionInclude, SourceDiscovery};
use crate::diag::WeftError;
use crate::fragments::fragment_variants;
use crate::fs::{CompanionFile, normalize_root, relative_display, safe_join};
use crate::source_text::frontmatter::declares_when;
use crate::source_text::template_tags::guard_includes;
use crate::template_imports;
use minijinja::{Environment, Error, ErrorKind};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The loader root for a skill source. A directory skill (`skills/name/SKILL.md`) resolves its
/// relative includes against its own directory; any other source (a flat skill, or a kind that
/// is flat-file-only) resolves against `source_dir`. This is the single, per-skill point of
/// skill-type detection (ADR-0007 §2).
pub(super) fn skill_loader_root<'a>(source_path: &'a Path, source_dir: &'a Path) -> &'a Path {
    if source_path.file_name() == Some(OsStr::new("SKILL.md")) {
        source_path.parent().unwrap_or(source_dir)
    } else {
        source_dir
    }
}

pub(super) fn template_loader(
    loader_root: &Path,
    containment_root: Option<(PathBuf, bool)>,
    ctx: &RenderCtx<'_>,
) -> impl Fn(&str) -> Result<Option<String>, Error> + Send + Sync + 'static {
    use crate::companions::TemplateSelection::{Missing, Ordinary, Selected};

    let loader_root = loader_root.to_path_buf();
    let sources = ctx.sources().clone();
    let project_root = ctx.project_root.to_path_buf();
    let host = ctx.host.id;
    move |name| {
        let Some(candidate) = safe_join(&loader_root, name) else {
            return Ok(None);
        };
        let selected = sources.select_template(&candidate, host);
        let candidate = match selected {
            Selected(path) => path.to_path_buf(),
            Missing => return Ok(None),
            Ordinary => candidate,
        };
        if sources.is_literal_markdown(&candidate) {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!("literal_markdown file `{name}` cannot be loaded as a template"),
            ));
        }
        let target = match candidate.canonicalize() {
            Ok(path) => path,
            Err(_) if containment_root.is_none() => return read_contained_template(&candidate),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && !candidate.is_symlink() => {
                return Ok(None);
            },
            Err(err) => {
                return Err(Error::new(
                    ErrorKind::InvalidOperation,
                    format!("template `{name}` cannot be resolved inside the project"),
                )
                .with_source(err));
            },
        };
        if let Some((root, plugin_file)) = &containment_root {
            check_template_target(root, *plugin_file, &target, name)?;
        }
        if aliases_marked_fragment(&project_root, &target)
            || (sources.is_variant(&candidate, &target)
                && !(matches!(selected, Selected(_))
                    && sources.is_selected_markdown(&candidate, &target, host)))
        {
            return Err(raw_variant_error(
                name,
                variant_label(&project_root, &target),
            ));
        }
        if let Some(rejected) = sources.rejected_template(&project_root, &candidate, &target) {
            return Err(rejected.into_template_error());
        }
        read_contained_template(&target)
    }
}

pub(super) fn check_template_target(
    root: &Path,
    plugin: bool,
    target: &Path,
    name: &str,
) -> Result<(), Error> {
    let root = normalize_root(root).canonicalize().map_err(|err| {
        Error::new(
            ErrorKind::InvalidOperation,
            "could not resolve template unit",
        )
        .with_source(err)
    })?;
    if target.starts_with(&root) {
        return Ok(());
    }
    let message = if plugin {
        let target = relative_display(root.parent().unwrap_or(&root), target);
        format!("template `{name}` resolves outside the plugin to `{target}`")
    } else {
        format!("resolves outside the project: `{name}`")
    };
    Err(Error::new(ErrorKind::InvalidOperation, message))
}

pub(super) fn aliases_marked_fragment(project_root: &Path, target: &Path) -> bool {
    target.iter().any(weaft_hosts::variants::has_variant_marker)
        && project_root
            .join("fragments")
            .canonicalize()
            .ok()
            .and_then(|root| target.strip_prefix(root).ok())
            .is_some_and(|relative| {
                relative
                    .iter()
                    .any(weaft_hosts::variants::has_variant_marker)
            })
}

pub(super) fn read_contained_template(candidate: &Path) -> Result<Option<String>, Error> {
    match std::fs::read_to_string(candidate) {
        Ok(body) => Ok(Some(body)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => {
            Err(Error::new(ErrorKind::InvalidOperation, "could not read template").with_source(err))
        },
    }
}

// Normalize before the include parser and renderer inspect the template.
pub(super) fn prepare_template(source: Cow<'_, str>) -> Cow<'_, str> {
    let source = if source.contains("\r\n") {
        Cow::Owned(source.replace("\r\n", "\n"))
    } else {
        source
    };
    let source = match guard_includes(&source) {
        Cow::Owned(guarded) => Cow::Owned(guarded),
        Cow::Borrowed(_) => source,
    };
    match template_imports::resolve_calls(&source) {
        Cow::Owned(resolved) => Cow::Owned(resolved),
        Cow::Borrowed(_) => source,
    }
}

pub(super) enum DeferredFragment {
    Guarded(String),
    Variant(PathBuf),
    Selected(PathBuf),
    Unavailable,
    Rejected(RejectedCompanionInclude),
}

pub(super) fn register_fragments(
    env: &mut Environment<'static>,
    ctx: &RenderCtx<'_>,
) -> Result<BTreeMap<String, DeferredFragment>, WeftError> {
    let mut deferred = BTreeMap::new();
    let families = fragment_variants(ctx.project_root)?;
    if let Some(error) = families.errors.first() {
        let name = relative_display(ctx.project_root, &error.authored);
        let source = Error::new(ErrorKind::InvalidOperation, error.reason.clone())
            .with_source(RawVariantInclude);
        return Err(render_error(ctx.host.id, &name, source));
    }
    for path in families.authored_members() {
        let name = relative_display(ctx.project_root, path);
        if name.contains("##") {
            deferred.insert(name, DeferredFragment::Variant(path.clone()));
        }
    }
    for (logical, selected) in families.select(ctx.host.id) {
        let name = relative_display(Path::new(""), logical);
        if families.is_varied(logical) {
            let entry = selected.map_or(DeferredFragment::Unavailable, |path| {
                DeferredFragment::Selected(path.clone())
            });
            deferred.insert(name, entry);
            continue;
        }
        let path = selected.expect("ordinary fragment has a fallback");
        let target = path.canonicalize().map_err(|source| WeftError::Read {
            path: path.clone(),
            source,
        })?;
        if ctx.sources().is_variant(path, &target) {
            let label = variant_label(ctx.project_root, &target).to_path_buf();
            deferred.insert(name, DeferredFragment::Variant(label));
            continue;
        }
        if let Some(rejected) = ctx
            .sources()
            .rejected_template(ctx.project_root, path, &target)
        {
            deferred.insert(name, DeferredFragment::Rejected(rejected));
            continue;
        }
        let body = std::fs::read_to_string(&target).map_err(|source| WeftError::Read {
            path: path.clone(),
            source,
        })?;
        if declares_when(&body) {
            // Diagnose a reached annotation even when the annotated body does not parse.
            deferred.insert(name, DeferredFragment::Guarded(body));
        } else {
            env.add_template_owned(name.clone(), prepare_template(body.into()).into_owned())
                .map_err(|source| render_error(ctx.host.id, &name, source))?;
        }
    }
    Ok(deferred)
}

pub(crate) fn check_standalone_markdown(
    file: &CompanionFile,
    (sources, project_root, host): (&SourceDiscovery, &Path, &'static str),
) -> Result<(), WeftError> {
    if sources.is_variant(&file.authored, &file.target)
        && !sources.is_selected_markdown(&file.authored, &file.target, host)
    {
        let label = relative_display(project_root, &file.authored);
        return Err(render_error(
            host,
            &label,
            raw_variant_error(&label, variant_label(project_root, &file.target)),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "loader_tests.rs"]
mod tests;
