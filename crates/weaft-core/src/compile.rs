//! Render a compiled [`Artifact`] to a host-specific string via minijinja.
//!
//! **Loader root** is per-skill-type: flat skills (`skills/name.md`) use the project root;
//! directory skills (`skills/name/SKILL.md`) use the skill's own directory so that
//! `{% include "phases/..." %}` paths resolve relative to the skill.
//!
//! **Fragment pre-registration**: at environment setup, all files under `fragments/` at
//! the project root are registered as named templates (e.g. `"fragments/footer.md.j2"`).
//! Named templates resolve before the loader, so `{% include "fragments/..." %}` works
//! from both flat and directory skills, and flat-skill output is byte-identical before
//! and after this change.
//!
//! `UndefinedBehavior::Strict` is set — a `{{ host.* }}` typo is a hard error by design.

use crate::companions::{
    CompanionCandidate, CompanionFinding, RejectedCompanionInclude, SourceDiscovery,
};
use crate::diag::WeftError;
use crate::dispatch::{DispatchRun, DispatchSite, RoleLookup};
use crate::fs::{CompanionFile, normalize_root};
use crate::ir::{Agent, Artifact, ProjectInfo, Skill, SkillMeta, Unit};
use crate::operations::Caller;
use crate::params::{ParamValues, SelectionParams};
use crate::parse::template_tags::{INCLUDE_GUARD, guard_includes};
use crate::parse::{leading_frontmatter, parse_yaml, yaml_label, yaml_span};
use crate::pipeline::resolve::Scope;
use crate::read_companion::{CompanionReader, CopiedCompanions};
use crate::template_imports;
use minijinja::value::{DynObject, Enumerator, Object, Rest, ValueKind};
use minijinja::{
    Environment, Error, ErrorKind, Output, State, UndefinedBehavior, Value, context,
    escape_formatter,
};
use serde::Serialize;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use walkdir::WalkDir;
use weaft_hosts::capability::{Disposition, HostCapabilities, KindCapabilities, by_id, known_ids};
use weaft_hosts::kind::ArtifactKind;

/// The built-in `ask` macro. Skills and subagents get the import auto-prepended by the
/// compiler, so their bodies call `{{ ask("...", ...) }}` directly with no manual import.
/// Instructions still import it explicitly with `{% from "weaft/ask.j2" import ask %}`.
/// Registered as a borrowed template, which minijinja resolves *before* consulting the
/// project-root loader — so it coexists with `{% include "fragments/..." %}` without
/// shadowing project files.
pub(crate) const ASK_NAME: &str = "weaft/ask.j2";
const ASK_J2: &str = include_str!("templates/ask.j2");

/// The auto-prepended import that makes the [`ASK_J2`] `ask` macro callable without a manual
/// `{% from ... %}` in skill and subagent bodies. The `{%- -%}` whitespace control is load-bearing:
/// a bare `{% %}` tag leaves the trailing newline in place, leaking a leading `\n` into every
/// rendered artifact; the trimming variant renders to an empty string so output stays byte-identical
/// to rendering the body alone.
const ASK_IMPORT: &str = "{%- from \"weaft/ask.j2\" import ask -%}";
const DISPATCH_NAME: &str = "weaft/dispatch.j2";
const DISPATCH_J2: &str = include_str!("templates/dispatch.j2");
const DISPATCH_IMPORT: &str = "{%- from \"weaft/dispatch.j2\" import dispatch -%}";

/// The loader root for a skill source. A directory skill (`skills/name/SKILL.md`) resolves its
/// relative includes against its own directory; any other source (a flat skill, or a kind that
/// is flat-file-only) resolves against `source_dir`. This is the single, per-skill point of
/// skill-type detection (ADR-0007 §2).
fn skill_loader_root<'a>(source_path: &'a Path, source_dir: &'a Path) -> &'a Path {
    if source_path.file_name() == Some(OsStr::new("SKILL.md")) {
        source_path.parent().unwrap_or(source_dir)
    } else {
        source_dir
    }
}

/// Match `minijinja::path_loader`'s path join rules without broadening accepted template paths.
pub(crate) fn safe_join(base: &Path, template: &str) -> Option<PathBuf> {
    let mut rv = base.to_path_buf();
    for segment in template.split('/') {
        if segment.starts_with('.') || segment.contains('\\') {
            return None;
        }
        rv.push(segment);
    }
    Some(rv)
}

/// `path` relative to `root`, with `/` separators.
pub(crate) fn relative_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn check_fragment_root(project_root: &Path, contained: bool) -> std::io::Result<()> {
    let fragments = project_root.join("fragments");
    if !contained || !fragments.is_symlink() {
        return Ok(());
    }
    let root = std::fs::canonicalize(normalize_root(project_root))?;
    let target = std::fs::canonicalize(fragments).map_err(|source| {
        std::io::Error::new(
            source.kind(),
            format!(
                "`fragments` is a symlink that cannot be resolved inside the project: {source}"
            ),
        )
    })?;
    if !target.starts_with(root) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "resolves outside the project: `fragments`",
        ));
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
#[error("{}", weaft_hosts::rules::WLP019.code())]
struct RawVariantInclude;

pub fn is_raw_variant_include(error: &WeftError) -> bool {
    has_cause::<RawVariantInclude>(error)
}

pub fn is_operation_failure(error: &WeftError) -> bool {
    has_cause::<crate::operations::OperationFailure>(error)
}

fn has_cause<E: std::error::Error + 'static>(error: &WeftError) -> bool {
    let mut cause: &(dyn std::error::Error + 'static) = error;
    while let Some(source) = cause.source() {
        if source.is::<E>() {
            return true;
        }
        cause = source;
    }
    false
}

fn raw_variant_error(name: &str, target: &Path) -> Error {
    Error::new(
        ErrorKind::InvalidOperation,
        format!(
            "use a separate include path for raw variant templates: `{name}` resolves to `{}`",
            target.display()
        ),
    )
    .with_source(RawVariantInclude)
}

fn template_loader(
    loader_root: &Path,
    containment_root: Option<(PathBuf, bool)>,
    ctx: &RenderCtx<'_>,
) -> impl Fn(&str) -> Result<Option<String>, Error> + Send + Sync + 'static {
    use crate::companions::TemplateSelection::{Missing, Ordinary, Selected};

    let loader_root = loader_root.to_path_buf();
    let sources = ctx.sources.clone();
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

fn check_template_target(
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

fn aliases_marked_fragment(project_root: &Path, target: &Path) -> bool {
    target.iter().any(crate::fs::has_variant_marker)
        && project_root
            .join("fragments")
            .canonicalize()
            .ok()
            .and_then(|root| target.strip_prefix(root).ok())
            .is_some_and(|relative| relative.iter().any(crate::fs::has_variant_marker))
}

fn read_contained_template(candidate: &Path) -> Result<Option<String>, Error> {
    match std::fs::read_to_string(candidate) {
        Ok(body) => Ok(Some(body)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => {
            Err(Error::new(ErrorKind::InvalidOperation, "could not read template").with_source(err))
        },
    }
}

// Normalize before the include parser and renderer inspect the template.
fn prepare_template(source: Cow<'_, str>) -> Cow<'_, str> {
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

enum DeferredFragment {
    Guarded(String),
    Variant(PathBuf),
    Selected(PathBuf),
    Unavailable,
    Rejected(RejectedCompanionInclude),
}

fn variant_label<'a>(root: &Path, target: &'a Path) -> &'a Path {
    target.strip_prefix(root).unwrap_or(target)
}

fn register_fragments(
    env: &mut Environment<'static>,
    ctx: &RenderCtx<'_>,
) -> Result<BTreeMap<String, DeferredFragment>, WeftError> {
    let mut deferred = BTreeMap::new();
    let families = crate::companions::fragment_variants(ctx.project_root)?;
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
        if ctx.sources.is_variant(path, &target) {
            let label = variant_label(ctx.project_root, &target).to_path_buf();
            deferred.insert(name, DeferredFragment::Variant(label));
            continue;
        }
        if let Some(rejected) = ctx
            .sources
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

pub(crate) fn fragment_files(project_root: &Path) -> Result<Vec<(String, PathBuf)>, WeftError> {
    let fragments_dir = project_root.join("fragments");
    let mut files = Vec::new();
    if !fragments_dir.is_dir() {
        return Ok(files);
    }
    for entry in WalkDir::new(&fragments_dir).sort_by_file_name() {
        let entry = entry.map_err(|source| WeftError::Read {
            path: source
                .path()
                .map_or_else(|| fragments_dir.clone(), Path::to_path_buf),
            source: source.into(),
        })?;
        if entry.file_type().is_file() {
            let path = entry.into_path();
            files.push((relative_display(project_root, &path), path));
        }
    }
    Ok(files)
}

pub(crate) fn declares_when(src: &str) -> bool {
    leading_frontmatter(src)
        .and_then(|(header, _)| parse_yaml::<yaml_serde::Mapping>(header).ok())
        .is_some_and(|header| header.contains_key("when"))
}

fn check_include(
    state: &State<'_, '_>,
    argument: Value,
    annotations: &Mutex<BTreeSet<String>>,
) -> Result<Value, Error> {
    // MiniJinja tries iterable choices in order, and stops at the first existing template.
    let object = argument.as_object();
    let choices = object
        .and_then(DynObject::try_iter)
        .into_iter()
        .flatten()
        .chain(object.is_none().then(|| argument.clone()));
    for choice in choices {
        let Some(name) = choice.as_str() else {
            break;
        };
        let template = state.get_template(name);
        if annotations
            .lock()
            .expect("annotation index poisoned")
            .contains(name)
        {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!(
                    "included template `{name}` declares `when:`; use a caller-side {{% if %}} guard instead"
                ),
            ));
        }
        match template {
            Ok(_) => break,
            Err(err) if err.kind() == ErrorKind::TemplateNotFound => {},
            Err(err) => return Err(err),
        }
    }
    Ok(argument)
}

/// Build a minijinja environment whose loader is rooted at `loader_root` and whose named-template
/// table is pre-seeded from `project_root/fragments/`.
///
/// `loader_root` serves `{% include "phases/..." %}` (relative to a directory skill, or the
/// project root for flat sources). Eligible files under `project_root/fragments/` are keyed by
/// their project-root-relative, forward-slash paths, so
/// `{% include "fragments/..." %}` resolves via the table for both flat and directory skills —
/// named templates resolve before the loader is consulted. A missing `fragments/` directory is not
/// an error; a read failure on a file that exists is (ADR-0007 §4).
fn environment(loader_root: &Path, ctx: &RenderCtx<'_>) -> Result<Environment<'static>, WeftError> {
    render_environment(
        loader_root,
        ctx,
        (loader_root != ctx.source_dir).then_some((ctx.source_dir, false)),
    )
}

fn render_environment(
    loader_root: &Path,
    ctx: &RenderCtx<'_>,
    local_boundary: Option<(&Path, bool)>,
) -> Result<Environment<'static>, WeftError> {
    let project_root = ctx.project_root;
    let enforce_containment = ctx.project.plugins_dir.is_some();
    let host = ctx.host.id;
    let mut env = expression_environment(host);
    env.set_keep_trailing_newline(true);
    // A parse error here is a weaft bug, not user input — fail loudly at first render.
    env.add_template(ASK_NAME, ASK_J2)
        .expect("built-in weaft/ask.j2 macro template must compile");
    check_fragment_root(project_root, enforce_containment).map_err(|source| {
        let error = Error::new(ErrorKind::InvalidOperation, source.to_string()).with_source(source);
        render_error(host, "fragments", error)
    })?;
    let deferred = register_fragments(&mut env, ctx)?;
    let containment_root = local_boundary
        .map(|(path, plugin_file)| (path.to_owned(), plugin_file))
        .or_else(|| enforce_containment.then(|| (project_root.to_owned(), false)));
    let loader = template_loader(loader_root, containment_root, ctx);
    let annotations = Arc::new(Mutex::new(BTreeSet::new()));
    let loader_annotations = Arc::clone(&annotations);
    env.set_loader(move |name| {
        if name == "weaft/ops.j2" {
            return Ok(Some(
                concat!(
                    include_str!("templates/ops.j2"),
                    "\n",
                    include_str!("templates/workflow.j2")
                )
                .to_owned(),
            ));
        }
        let source = match deferred.get(name) {
            Some(DeferredFragment::Variant(target)) => return Err(raw_variant_error(name, target)),
            Some(DeferredFragment::Rejected(rejected)) => {
                return Err(rejected.clone().into_template_error());
            },
            Some(DeferredFragment::Guarded(body)) => Some(Cow::Borrowed(body.as_str())),
            Some(DeferredFragment::Selected(path)) => {
                read_contained_template(path)?.map(Cow::Owned)
            },
            Some(DeferredFragment::Unavailable) => None,
            None => loader(name)?.map(Cow::Owned),
        };
        Ok(source.map(|body| {
            if declares_when(&body) {
                loader_annotations
                    .lock()
                    .expect("annotation index poisoned")
                    .insert(name.to_owned());
            }
            prepare_template(body).into_owned()
        }))
    });
    env.add_filter(
        INCLUDE_GUARD,
        move |state: &State<'_, '_>, argument: Value| check_include(state, argument, &annotations),
    );
    Ok(env)
}

fn expression_environment(host: &'static str) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    env.set_formatter(format_value);
    env.add_function("host_is", move |ids: Rest<String>| host_matches(host, &ids));
    env
}

/// Prints literals in the lowercase form templates write them in. MiniJinja 2.24 switched to
/// Python's `True`, `False` and `None`, which would change every existing project's output.
fn format_value(out: &mut Output<'_>, state: &State<'_, '_>, value: &Value) -> Result<(), Error> {
    match value.kind() {
        ValueKind::Bool
        | ValueKind::None
        | ValueKind::Seq
        | ValueKind::Iterable
        | ValueKind::Map => {
            escape_formatter(out, state, &Value::from(format!("{:?}", Lowercase(value))))
        },
        _ => escape_formatter(out, state, value),
    }
}

/// A value printed as MiniJinja prints it, except for the case of its literals.
struct Lowercase<'a>(&'a Value);

impl fmt::Debug for Lowercase<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.0;
        match value.kind() {
            ValueKind::Bool => f.write_str(if value.is_true() { "true" } else { "false" }),
            ValueKind::None => f.write_str("none"),
            ValueKind::Map => {
                let mut map = f.debug_map();
                for key in value.try_iter().into_iter().flatten() {
                    let item = value.get_item(&key).unwrap_or_default();
                    map.entry(&Lowercase(&key), &Lowercase(&item));
                }
                map.finish()
            },
            // An iterable without a length may be a stream, which printing must not consume.
            ValueKind::Seq | ValueKind::Iterable if value.len().is_some() => {
                let mut list = f.debug_list();
                for item in value.try_iter().into_iter().flatten() {
                    list.entry(&Lowercase(&item));
                }
                list.finish()
            },
            _ => fmt::Debug::fmt(value, f),
        }
    }
}

fn host_matches(host: &str, ids: &[String]) -> Result<bool, Error> {
    let mut matches = false;
    for id in ids {
        if by_id(id).is_none() {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!(
                    "unknown host `{id}`; known hosts: {}",
                    known_ids().join(", ")
                ),
            ));
        }
        matches |= id == host;
    }
    Ok(matches)
}

fn render_error(host: &'static str, label: &str, source: Error) -> WeftError {
    WeftError::Render {
        host,
        artifact: label.to_owned(),
        source: Box::new(source),
    }
}

fn render_body(
    env: &Environment<'_>,
    (host, label): (&'static str, &str),
    body: &str,
    ctx: Value,
) -> Result<String, WeftError> {
    let body = format!("{}{body}", template_imports::OPERATIONS_PRELUDE);
    let body = prepare_template(body.into());
    env.template_from_str(&body)
        .and_then(|template| template.render(ctx))
        .map_err(|source| render_error(host, label, source))
}

/// The `{{ host.* }}` render context: host-wide facts (flattened, so
/// `host.display_name` stays addressable independently of kind), the capability cell for the
/// artifact being rendered (`host.kind.disposition`, `host.kind.format`), and a
/// `host.supports.<kind>` map answering whether the host can represent each kind.
///
/// The flattened host fields preserve the v1 template interface.
#[derive(Serialize)]
struct HostView<'a> {
    #[serde(flatten)]
    host: &'a HostCapabilities,
    /// The capability cell for the kind currently being rendered.
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'a KindCapabilities>,
    /// `supports[k]` is true when host kind `k`'s disposition is not `Drop` — i.e. the host can
    /// represent that kind (C-TEMPLATE-CONTEXT). Keyed by the kind's canonical snake_case name.
    supports: BTreeMap<&'static str, bool>,
}

/// Build the kind-scoped `host` projection for `artifact_kind` on `host`.
fn host_view(
    host: &HostCapabilities,
    artifact_kind: impl Into<Option<ArtifactKind>>,
) -> HostView<'_> {
    let supports = ArtifactKind::all()
        .iter()
        .map(|k| {
            let representable = host.kinds.get(*k).disposition != Disposition::Drop;
            (k.serde_name(), representable)
        })
        .collect();
    HostView {
        host,
        kind: artifact_kind.into().map(|kind| host.kinds.get(kind)),
        supports,
    }
}

/// Project metadata visible to templates. Lint-only input has no effect on rendering.
fn project_view(project: &ProjectInfo) -> Value {
    let ProjectInfo {
        name,
        version,
        description,
        meta,
        targets,
        parameters,
        settings,
        mcp_servers,
        ignore,
        plugin,
        lint: _,
        plugins_dir: _,
        marketplace: _,
        model_profiles: _,
        template_imports: _,
        shared_resources: _,
    } = project;
    context! {
        name => name,
        version => version,
        description => description,
        meta => meta,
        targets => targets,
        parameters => parameters,
        settings => settings,
        mcp_servers => mcp_servers,
        ignore => ignore,
        plugin => plugin,
    }
}

/// Plugin facts visible to templates as `{{ plugin.* }}` inside a plugin unit of a collection.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct PluginView<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub version: Option<&'a str>,
}

/// Everything one render needs besides the artifact itself.
#[derive(Debug, Clone)]
pub struct RenderCtx<'a> {
    /// The whole project's metadata: `{{ project.* }}`.
    pub project: &'a ProjectInfo,
    sources: SourceDiscovery,
    pub host: &'a HostCapabilities,
    pub params: &'a ParamValues,
    /// Root of the shared `fragments/` table.
    pub project_root: &'a Path,
    /// Loader root for flat sources (directory skills keep their own directory).
    pub source_dir: &'a Path,
    pub plugin: Option<PluginView<'a>>,
    pub(crate) scope: Scope<'a>,
    pub(crate) copied: CopiedCompanions,
}

impl<'a> RenderCtx<'a> {
    /// What `read_companion` copied into `skill` since the last call: one entry per file, with the
    /// finding its text raised.
    pub fn take_copied_companions(&self, skill: &Artifact) -> Vec<Option<CompanionFinding>> {
        self.copied.take(&skill.source_path)
    }

    pub(crate) fn sources(&self) -> &SourceDiscovery {
        &self.sources
    }

    /// The context for rendering `unit`'s artifacts on `host`. A plugin unit loads flat sources
    /// from its plugin directory and exposes `{{ plugin.* }}`; a flat or project-level unit loads
    /// from the project root and has no `plugin` variable (plan decision 6).
    pub fn for_unit(unit: Unit<'a>, host: &'a HostCapabilities, params: &'a ParamValues) -> Self {
        Self::with_sources(unit, host, params, &SourceDiscovery::new(unit.project))
    }

    pub fn with_sources(
        unit: Unit<'a>,
        host: &'a HostCapabilities,
        params: &'a ParamValues,
        sources: &SourceDiscovery,
    ) -> Self {
        Self {
            project: &unit.project.info,
            sources: sources.clone(),
            host,
            params,
            project_root: &unit.project.root,
            source_dir: unit.source_dir(),
            plugin: unit.plugin.map(|plugin| PluginView {
                name: &plugin.name,
                description: plugin.manifest.description.as_deref().unwrap_or(""),
                version: plugin.manifest.version.as_deref(),
            }),
            scope: Scope::for_unit(unit),
            copied: CopiedCompanions::default(),
        }
    }
}

/// Add `plugin` to a render context only inside a plugin unit, so a flat project's context is
/// unchanged and `{{ plugin.* }}` stays a strict-undefined error there.
fn with_plugin(context: Value, plugin: Option<PluginView<'_>>) -> Value {
    match plugin {
        Some(plugin) => context! { plugin => plugin, ..context },
        None => context,
    }
}

/// Render a skill body. Templates see `skill`, `project`, `host`, and `params`; `host` is the
/// [`HostView`] projection scoped to the `Skill` kind cell.
fn render_skill_with_dispatch(
    (skill, owner): (&Skill, Option<&Artifact>),
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<String, WeftError> {
    let loader_root = skill_loader_root(&skill.source_path, ctx.source_dir);
    let mut env = environment(loader_root, ctx)?;
    let context = skill_context(&skill.frontmatter, ctx);
    let companions = owner.and_then(|owner| {
        CompanionReader::new(owner, ctx, CompanionTemplate::skill(ctx, context.clone()))
    });
    install_dispatch(
        &mut env,
        (&skill.source_path, &skill.frontmatter.name),
        ctx,
        ((ArtifactKind::Skill, &skill.frontmatter.name), companions),
        dispatch,
    );
    let prelude = template_imports::prelude(&ctx.project.template_imports);
    let body = format!("{ASK_IMPORT}{DISPATCH_IMPORT}{prelude}\n{}", skill.body);
    render_body(&env, (ctx.host.id, &skill.frontmatter.name), &body, context)
}

fn skill_context(skill: &SkillMeta, ctx: &RenderCtx<'_>) -> Value {
    with_plugin(
        context! {
            skill => skill,
            project => project_view(ctx.project),
            host => host_view(ctx.host, ArtifactKind::Skill),
            params => ctx.params,
        },
        ctx.plugin,
    )
}

fn agent_local_containment<'a>(ctx: &RenderCtx<'a>) -> Option<&'a Path> {
    let placement = ctx
        .host
        .kinds
        .get(ArtifactKind::Subagent)
        .plugin
        .disposition;
    (ctx.plugin.is_some() && placement == weaft_hosts::capability::PluginDisposition::ReferenceFile)
        .then_some(ctx.source_dir)
}

/// Render a subagent body. Templates see `agent`, `project`, `host`, and `params`; `host` is the
/// [`HostView`] projection scoped to the `Subagent` kind cell.
fn render_agent_with_dispatch(
    agent: &Agent,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<String, WeftError> {
    let boundary = agent_local_containment(ctx).map(|path| (path, false));
    let mut env = render_environment(ctx.source_dir, ctx, boundary)?;
    install_dispatch(
        &mut env,
        (&agent.source_path, &agent.frontmatter.name),
        ctx,
        ((ArtifactKind::Subagent, &agent.frontmatter.name), None),
        dispatch,
    );
    let context = context! {
        agent => &agent.frontmatter,
        project => project_view(ctx.project),
        host => host_view(ctx.host, ArtifactKind::Subagent),
        params => ctx.params,
    };
    let prelude = template_imports::prelude(&ctx.project.template_imports);
    let body = format!("{ASK_IMPORT}{DISPATCH_IMPORT}{prelude}\n{}", agent.body);
    let context = with_plugin(context, ctx.plugin);
    render_body(&env, (ctx.host.id, &agent.frontmatter.name), &body, context)
}

/// Render an instruction body. Unlike skills/subagents an instruction carries no kind-specific
/// frontmatter object, so templates see only `project`, `host`, and `params`. The body is real
/// prose (parsed from `instructions/*.md`) that the matrix merges into a shared file
/// (`AGENTS.md` / `CLAUDE.md`), so it must be rendered, not discarded.
fn render_instruction(
    artifact: &Artifact,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<String, WeftError> {
    let mut env = environment(ctx.source_dir, ctx)?;
    install_dispatch(
        &mut env,
        (&artifact.source_path, &artifact.frontmatter.name),
        ctx,
        ((artifact.kind, &artifact.frontmatter.name), None),
        dispatch,
    );
    let context = context! {
        project => project_view(ctx.project),
        host => host_view(ctx.host, ArtifactKind::Instruction),
        params => ctx.params,
    };
    let context = with_plugin(context, ctx.plugin);
    let prelude = template_imports::prelude(&ctx.project.template_imports);
    let body = if prelude.is_empty() {
        Cow::Borrowed(artifact.body.as_str())
    } else {
        Cow::Owned(format!("{prelude}{{# #}}{}", artifact.body))
    };
    render_body(
        &env,
        (ctx.host.id, &artifact.frontmatter.name),
        &body,
        context,
    )
}

/// Render file-backed prose with its kind-scoped context, preserving authored trailing newlines as
/// LF unless the template trims them. Config-only kinds have no body.
pub fn render(artifact: &Artifact, ctx: &RenderCtx<'_>) -> Result<String, WeftError> {
    render_with_dispatch(artifact, ctx, None)
}

/// Render an artifact with access to eligible roles in its compilation unit.
pub fn render_scoped(
    artifact: &Artifact,
    ctx: &RenderCtx<'_>,
    lookup: &RoleLookup<'_>,
) -> Result<String, WeftError> {
    lookup.render(ctx, |dispatch| {
        render_with_dispatch(artifact, ctx, dispatch)
    })
}

pub(crate) fn render_with_dispatch(
    artifact: &Artifact,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<String, WeftError> {
    match artifact.kind {
        ArtifactKind::Skill => {
            let skill = Skill {
                frontmatter: artifact.frontmatter.to_skill_meta(),
                body: artifact.body.clone(),
                source_path: artifact.source_path.clone(),
            };
            render_skill_with_dispatch((&skill, Some(artifact)), ctx, dispatch)
        },
        ArtifactKind::Subagent => {
            let agent = Agent {
                frontmatter: artifact.frontmatter.to_agent_meta(),
                body: artifact.body.clone(),
                source_path: artifact.source_path.clone(),
            };
            render_agent_with_dispatch(&agent, ctx, dispatch)
        },
        ArtifactKind::Instruction => render_instruction(artifact, ctx, dispatch),
        ArtifactKind::Command
        | ArtifactKind::McpServer
        | ArtifactKind::Settings
        | ArtifactKind::Plugin
        | ArtifactKind::Hook
        | ArtifactKind::Ignore => Ok(String::new()),
    }
}

#[derive(Debug)]
pub enum CompanionRender {
    Emitted {
        bytes: Vec<u8>,
        findings: Vec<CompanionFinding>,
    },
    Omitted {
        when: String,
    },
}

/// Render one discovered candidate in the owning skill's compiler-provided context.
pub fn render_companion(
    owner: &Artifact,
    candidate: &CompanionCandidate,
    ctx: &RenderCtx<'_>,
) -> Result<CompanionRender, WeftError> {
    render_companion_with_dispatch(owner, candidate, ctx, None)
}

/// Render a companion with the same dispatch scope as its owning skill.
pub fn render_companion_scoped(
    owner: &Artifact,
    candidate: &CompanionCandidate,
    ctx: &RenderCtx<'_>,
    lookup: &RoleLookup<'_>,
) -> Result<CompanionRender, WeftError> {
    lookup.render(ctx, |dispatch| {
        render_companion_with_dispatch(owner, candidate, ctx, dispatch)
    })
}

fn render_companion_with_dispatch(
    owner: &Artifact,
    candidate: &CompanionCandidate,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<CompanionRender, WeftError> {
    let relative = relative_display(Path::new(""), &candidate.relative_path);
    let label = format!("{}/{relative}", owner.frontmatter.name);
    let skills_dir = ctx.source_dir.join(ArtifactKind::Skill.as_str());
    if owner.source_path.strip_prefix(ctx.project_root).ok()
        != Some(candidate.owner_source_path.as_path())
        || owner.source_path.parent().and_then(Path::parent) != Some(skills_dir.as_path())
    {
        let message = format!(
            "companion was discovered for owner `{}`, got skill `{}` in unit `{}`",
            candidate.owner_source_path.display(),
            relative_display(ctx.project_root, &owner.source_path),
            normalize_root(ctx.source_dir).display(),
        );
        let error = Error::new(ErrorKind::InvalidOperation, message);
        return Err(render_error(ctx.host.id, &label, error));
    }
    if !candidate.is_markdown() {
        return Ok(CompanionRender::Emitted {
            bytes: candidate.read_bytes()?,
            findings: Vec::new(),
        });
    }
    check_standalone_markdown(
        &candidate.file,
        (&ctx.sources, ctx.project_root, ctx.host.id),
    )?;
    let bytes = candidate.read_bytes()?;
    let skill = owner.frontmatter.to_skill_meta();
    render_file_markdown(
        (&candidate.source_path, &label),
        &bytes,
        ctx,
        FileTemplate::Skill {
            owner,
            context: skill_context(&skill, ctx),
        },
        dispatch,
    )
}

/// Render an eligible standalone plugin-root Markdown file in its owning plugin's context.
pub fn render_plugin_markdown(
    file: &CompanionFile,
    ctx: &RenderCtx<'_>,
) -> Result<CompanionRender, WeftError> {
    render_plugin_markdown_with_dispatch(file, ctx.source_dir, ctx, None)
}

/// Render plugin-root Markdown with access to eligible roles in the plugin.
pub fn render_plugin_markdown_scoped(
    file: &CompanionFile,
    ctx: &RenderCtx<'_>,
    lookup: &RoleLookup<'_>,
) -> Result<CompanionRender, WeftError> {
    render_shared_markdown_scoped(file, ctx.source_dir, ctx, lookup)
}

/// Render shared Markdown in its consumer's context with includes rooted at the shared source.
pub fn render_shared_markdown_scoped(
    file: &CompanionFile,
    root: &Path,
    ctx: &RenderCtx<'_>,
    lookup: &RoleLookup<'_>,
) -> Result<CompanionRender, WeftError> {
    lookup.render(ctx, |dispatch| {
        render_plugin_markdown_with_dispatch(file, root, ctx, dispatch)
    })
}

fn render_plugin_markdown_with_dispatch(
    file: &CompanionFile,
    root: &Path,
    ctx: &RenderCtx<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<CompanionRender, WeftError> {
    check_standalone_markdown(file, (&ctx.sources, ctx.project_root, ctx.host.id))?;
    let bytes = file.read_bytes()?;
    let source = file
        .authored
        .strip_prefix(ctx.project_root)
        .unwrap_or(&file.authored);
    let label = relative_display(ctx.project_root, &file.authored);
    let context = with_plugin(
        context! {
            project => project_view(ctx.project),
            host => host_view(ctx.host, None),
            params => ctx.params,
        },
        ctx.plugin,
    );
    render_file_markdown(
        (source, &label),
        &bytes,
        ctx,
        FileTemplate::Plugin { context, root },
        dispatch,
    )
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

enum FileTemplate<'a> {
    Skill { owner: &'a Artifact, context: Value },
    Plugin { context: Value, root: &'a Path },
}

impl<'a> FileTemplate<'a> {
    fn site(&self, label: &'a str) -> (ArtifactKind, &'a str) {
        match self {
            Self::Plugin { .. } => (ArtifactKind::Plugin, label),
            Self::Skill { owner, .. } => (ArtifactKind::Skill, &owner.frontmatter.name),
        }
    }
}

fn render_file_markdown(
    (source_path, label): (&Path, &str),
    bytes: &[u8],
    ctx: &RenderCtx<'_>,
    template: FileTemplate<'_>,
    dispatch: Option<&DispatchRun>,
) -> Result<CompanionRender, WeftError> {
    let source = std::str::from_utf8(bytes).map_err(|source| WeftError::Read {
        path: ctx.project_root.join(source_path),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, source),
    })?;
    let (when, body) = companion_header(source_path, source)?;
    let site = template.site(label);
    let (mut env, template, companions) = match template {
        FileTemplate::Skill { owner, context } => {
            let env = environment(skill_loader_root(&owner.source_path, ctx.source_dir), ctx)?;
            let template = CompanionTemplate::skill(ctx, context);
            let companions = CompanionReader::new(owner, ctx, template.clone());
            (env, template, companions)
        },
        FileTemplate::Plugin { context, root } => {
            let env = render_environment(root, ctx, Some((root, true)))?;
            let template = CompanionTemplate::new(DISPATCH_IMPORT, ctx, context);
            (env, template, None)
        },
    };
    if let Some(when) = when {
        let params = Value::from_serialize(ctx.params);
        if !condition_holds(ctx.host, label, &when, &params)? {
            return Ok(CompanionRender::Omitted { when });
        }
    }
    install_dispatch(
        &mut env,
        (source_path, label),
        ctx,
        (site, companions),
        dispatch,
    );
    let (rendered, finding) = template.render(&env, (ctx.host.id, label), body)?;
    Ok(CompanionRender::Emitted {
        bytes: rendered.into_bytes(),
        findings: finding.into_iter().collect(),
    })
}

/// The bindings and context a companion body renders with, whether it ships or is copied.
#[derive(Clone)]
pub(crate) struct CompanionTemplate {
    bindings: String,
    context: Value,
}

impl CompanionTemplate {
    fn new(imports: &str, ctx: &RenderCtx<'_>, context: Value) -> Self {
        let prelude = template_imports::prelude(&ctx.project.template_imports);
        // Separate the trimming imports from the authored leading whitespace.
        let bindings = format!("{imports}{prelude}{{# #}}");
        Self { bindings, context }
    }

    fn skill(ctx: &RenderCtx<'_>, context: Value) -> Self {
        Self::new(&format!("{ASK_IMPORT}{DISPATCH_IMPORT}"), ctx, context)
    }

    /// Render `body` and flag text that came out blank.
    pub(crate) fn render(
        &self,
        env: &Environment<'_>,
        (host, label): (&'static str, &str),
        body: &str,
    ) -> Result<(String, Option<CompanionFinding>), WeftError> {
        let template = format!("{}{body}", self.bindings);
        let rendered = render_body(env, (host, label), &template, self.context.clone())?;
        let blank = !body.trim().is_empty() && rendered.trim().is_empty();
        let finding = blank.then(|| CompanionFinding::EmptyRender {
            host,
            message: format!(
                "{host}: {label} rendered as whitespace; use `when:` for an intentional omission"
            ),
        });
        Ok((rendered, finding))
    }
}

fn install_dispatch(
    env: &mut Environment<'static>,
    (source, caller): (&Path, &str),
    ctx: &RenderCtx<'_>,
    ((kind, owner), companions): Caller<'_>,
    dispatch: Option<&DispatchRun>,
) {
    crate::operations::register(env, ctx, ((kind, owner), companions), dispatch);
    template_imports::register_operations(env, &ctx.project.template_imports);
    if !ctx.project.template_imports.is_empty() {
        template_imports::register(env, &ctx.project.template_imports);
    }
    env.add_template(DISPATCH_NAME, DISPATCH_J2)
        .expect("built-in dispatch macro template must compile");
    if ctx.host.id == "codex" {
        let site = DispatchSite {
            host: ctx.host.id,
            caller: caller.to_owned(),
            source: relative_display(ctx.project_root, source),
            in_skill: kind == ArtifactKind::Skill,
        };
        let dispatch = dispatch.cloned();
        env.add_function("weaft_codex_dispatch", move |role: String| {
            let run = dispatch
                .as_ref()
                .ok_or_else(|| site.error("missing role lookup context"))?;
            run.launch(&role, &site)
        });
    }
}

pub(crate) fn companion_header<'a>(
    path: &Path,
    source: &'a str,
) -> Result<(Option<String>, &'a str), WeftError> {
    let Some((header, body)) = leading_frontmatter(source) else {
        return Ok((None, source));
    };
    if header.trim().is_empty() {
        return Ok((None, body));
    }
    let invalid = |label, span| WeftError::Frontmatter {
        path: path.to_path_buf(),
        src: header.to_owned(),
        span,
        label,
    };
    let mapping = parse_yaml::<yaml_serde::Mapping>(header)
        .map_err(|err| invalid(yaml_label(&err), yaml_span(&err, header)))?;
    let span = (0, header.len()).into();
    for key in mapping.keys() {
        if key.as_str() != Some("when") {
            return Err(invalid(
                format!("unknown companion frontmatter key {key:?}; expected `when`"),
                span,
            ));
        }
    }
    let when = mapping
        .get("when")
        .map(|value| {
            value.as_str().map(str::to_owned).ok_or_else(|| {
                invalid(
                    "`when` must be a YAML string containing an expression".to_owned(),
                    span,
                )
            })
        })
        .transpose()?;
    Ok((when, body))
}

/// Check target support and evaluate the artifact condition without reading its body.
pub fn artifact_enabled_for(
    artifact: &Artifact,
    host: &HostCapabilities,
    params: &ParamValues,
) -> Result<bool, WeftError> {
    if !artifact.frontmatter.targets.supports(host.id) {
        return Ok(false);
    }
    let Some(when) = artifact.frontmatter.when.as_deref() else {
        return Ok(true);
    };
    let label = artifact.source_path.display().to_string();
    condition_holds(host, &label, when, &Value::from_serialize(params))
}

/// Lint still evaluates independent guards after an override fails coercion.
pub fn lint_artifact_enabled_for(
    artifact: &Artifact,
    host: &HostCapabilities,
    values: &SelectionParams,
) -> Result<Option<bool>, WeftError> {
    if values.unresolved.is_empty() {
        return artifact_enabled_for(artifact, host, &values.values).map(Some);
    }
    if !artifact.frontmatter.targets.supports(host.id) {
        return Ok(Some(false));
    }
    let Some(when) = artifact.frontmatter.when.as_deref() else {
        return Ok(Some(true));
    };
    let unresolved_read = Arc::new(AtomicBool::new(false));
    let params = Value::from_object(GuardParams {
        known: values.values.clone(),
        unresolved: values.unresolved.clone(),
        unresolved_read: unresolved_read.clone(),
    });
    let env = expression_environment(host.id);
    let label = artifact.source_path.display().to_string();
    let result = eval_when_value(&env, &label, when, host, &params);
    if unresolved_read.load(Ordering::Relaxed) {
        Ok(None)
    } else {
        result.map(Some)
    }
}

#[derive(Debug)]
struct GuardParams {
    known: ParamValues,
    unresolved: BTreeSet<String>,
    unresolved_read: Arc<AtomicBool>,
}

impl Object for GuardParams {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let key = key.as_str()?;
        if self.unresolved.contains(key) {
            self.unresolved_read.store(true, Ordering::Relaxed);
        }
        self.known.get(key).map(Value::from_serialize)
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        // A whole-map operation can observe keys that failed to resolve.
        self.unresolved_read.store(true, Ordering::Relaxed);
        let keys = self
            .known
            .keys()
            .map(|key| Value::from(key.as_str()))
            .collect::<Vec<_>>();
        Enumerator::Iter(Box::new(keys.into_iter()))
    }
}

/// Evaluate a `when:` with the host and parameters only, before any operation is available.
pub(crate) fn condition_holds(
    host: &HostCapabilities,
    label: &str,
    when: &str,
    params: &Value,
) -> Result<bool, WeftError> {
    eval_when_value(&expression_environment(host.id), label, when, host, params)
}

fn eval_when_value(
    env: &Environment<'static>,
    label: &str,
    when: &str,
    host: &HostCapabilities,
    params: &Value,
) -> Result<bool, WeftError> {
    let value = env
        .compile_expression_owned(when.to_owned())
        .and_then(|expr| expr.eval(context! { host, params }))
        .map_err(|source| render_error(host.id, label, source))?;
    if value.kind() == ValueKind::Bool {
        Ok(value.is_true())
    } else {
        Err(render_error(
            host.id,
            label,
            Error::new(
                ErrorKind::InvalidOperation,
                format!(
                    "`when:` must return a Boolean, got {}; declare its parameter with `type: bool`",
                    value.kind()
                ),
            ),
        ))
    }
}

/// A flat-project render context rooted at `root`, for the unit tests below.
#[cfg(test)]
fn flat_ctx<'a>(
    project: &'a ProjectInfo,
    host: &'a HostCapabilities,
    params: &'a ParamValues,
    root: &'a Path,
) -> RenderCtx<'a> {
    let loaded = crate::ir::Project {
        info: project.clone(),
        artifacts: Vec::new(),
        root: root.to_path_buf(),
        collection: None,
        warnings: Vec::new(),
    };
    RenderCtx {
        project,
        sources: SourceDiscovery::new(&loaded),
        host,
        params,
        project_root: root,
        source_dir: root,
        plugin: None,
        scope: Scope::Project,
        copied: CopiedCompanions::default(),
    }
}

#[cfg(test)]
#[path = "compile_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "compile_kind_scoped_context_tests.rs"]
mod kind_scoped_context_tests;

#[cfg(test)]
#[path = "compile_skill_dir_loader_tests.rs"]
mod skill_dir_loader_tests;

#[cfg(test)]
#[path = "compile_unit_context_tests.rs"]
mod unit_context_tests;
