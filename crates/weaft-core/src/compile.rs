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

/// Render a skill body. Templates see `skill`, `project`, `host`, and `params`. The `host`
/// context is the [`HostView`] projection scoped to the `Skill` kind cell.
#[cfg(test)]
pub(crate) fn render_skill(skill: &Skill, ctx: &RenderCtx<'_>) -> Result<String, WeftError> {
    render_skill_with_dispatch((skill, None), ctx, None)
}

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

/// Render a subagent body. Templates see `agent`, `project`, `host`, and `params`. The `host`
/// context is the [`HostView`] projection scoped to the `Subagent` kind cell.
#[cfg(test)]
pub(crate) fn render_agent(agent: &Agent, ctx: &RenderCtx<'_>) -> Result<String, WeftError> {
    render_agent_with_dispatch(agent, ctx, None)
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
mod tests {
    use super::*;
    use crate::ir::{Agent, AgentMeta, SkillMeta, Targets};
    use std::collections::BTreeMap;
    use weaft_hosts::capability::{AGENTS_MD, CLAUDE_CODE, CURSOR, OPENCODE};

    fn skill(body: &str) -> Skill {
        Skill {
            frontmatter: SkillMeta {
                name: "demo".into(),
                description: "d".into(),
                targets: Targets::default(),
            },
            body: body.into(),
            source_path: "demo.md".into(),
        }
    }

    fn project() -> ProjectInfo {
        ProjectInfo {
            name: "proj".into(),
            version: "0.1.0".into(),
            description: String::new(),
            meta: Default::default(),
            targets: Targets::default(),
            parameters: BTreeMap::new(),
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
    fn reference_role_selects_authored_local_containment() {
        let info = project();
        let params = ParamValues::default();
        let mut ctx = flat_ctx(
            &info,
            &weaft_hosts::capability::CODEX,
            &params,
            Path::new("collection"),
        );
        assert_eq!(agent_local_containment(&ctx), None);
        ctx.source_dir = Path::new("collection/plugins/author");
        ctx.plugin = Some(PluginView {
            name: "author",
            description: "",
            version: None,
        });
        assert_eq!(agent_local_containment(&ctx), Some(ctx.source_dir));
        ctx.host = &CLAUDE_CODE;
        assert_eq!(agent_local_containment(&ctx), None);
    }

    #[test]
    fn project_info_template_context_ignores_new_keys() {
        let body = "{{ project }}";
        let plain = render_skill(
            &skill(body),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        let with_keys = ProjectInfo {
            plugins_dir: Some(yaml_serde::Value::String("plugins".into())),
            marketplace: Some(yaml_serde::from_str("{name: m, owner: {name: o}}").unwrap()),
            ..project()
        };
        let keyed = render_skill(
            &skill(body),
            &flat_ctx(&with_keys, &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert_eq!(plain, keyed);
    }

    #[test]
    fn renders_skill_name_and_host() {
        let s = skill("# {{ skill.name }} on {{ host.display_name }}");
        let out = render_skill(
            &s,
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert_eq!(out, "# demo on Claude Code");
    }

    #[test]
    fn host_branch_differs_per_target() {
        let body = "{% if host.permission_model == \"explicit\" %}ASK{% else %}GATE{% endif %}";
        let claude = render_skill(
            &skill(body),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        let cursor = render_skill(
            &skill(body),
            &flat_ctx(&project(), &CURSOR, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert_eq!(claude, "ASK");
        assert_eq!(cursor, "GATE");
    }

    /// Every expected line is the v0.1.0 binary's output for the same template.
    #[test]
    fn printed_values_keep_lowercase_literals() {
        for (body, expected) in [
            ("{{ true }} {{ false }} {{ none }}", "true false none"),
            ("{{ 1 == 1 }} {{ 1 in [2] }}", "true false"),
            (
                r#"{{ [true, none, "a", 1.0, 2] }}"#,
                r#"[true, none, "a", 1.0, 2]"#,
            ),
            (
                r#"{{ {"k": true, "n": {"x": none}} }}"#,
                r#"{"k": true, "n": {"x": none}}"#,
            ),
            (
                "{{ [[true], (none,)] }} {{ {true: 1} }}",
                "[[true], [none]] {true: 1}",
            ),
            ("{{ [] }} {{ {} }} {{ range(3) }}", "[] {} [0, 1, 2]"),
            (r#"{{ ["a\"b\nc'"] }}"#, r#"["a\"b\nc'"]"#),
            ("{{ [true] | reverse }}", "[true]"),
            ("{% set y %}{{ true }}{% endset %}{{ y ~ '!' }}", "true!"),
            ("{{ 'True' }} {{ ['None'] }}", r#"True ["None"]"#),
        ] {
            let rendered = render_skill(
                &skill(body),
                &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
            )
            .unwrap();
            assert_eq!(rendered, expected, "{body}");
        }
    }

    #[test]
    fn undefined_capability_is_error() {
        let s = skill("{{ host.nonexistent_field }}");
        assert!(
            render_skill(
                &s,
                &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new("."))
            )
            .is_err()
        );
    }

    fn agent(body: &str) -> Agent {
        Agent {
            frontmatter: AgentMeta {
                name: "demo-agent".into(),
                description: "d".into(),
                tools: Vec::new(),
                model: None,
                readonly: None,
                is_background: None,
                targets: Targets::default(),
            },
            body: body.into(),
            source_path: "demo-agent.md".into(),
        }
    }

    const ASK_BODY: &str = "{{ ask(\"Pick one\", options=[\"a\", \"b\"]) }}";

    #[test]
    fn ask_macro_emits_structured_tool_for_claude_skill() {
        let out = render_skill(
            &skill(ASK_BODY),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(out.contains("AskUserQuestion"), "got: {out}");
        assert!(out.contains("Pick one"));
        assert!(out.contains("options: a, b"));
    }

    #[test]
    fn ask_macro_uses_non_blocking_phrasing_for_cursor() {
        let out = render_skill(
            &skill(ASK_BODY),
            &flat_ctx(&project(), &CURSOR, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(!out.contains("AskUserQuestion"));
        assert!(out.contains("ask question tool"));
        assert!(out.contains("keep working"));
    }

    #[test]
    fn ask_macro_falls_back_to_prose_for_agents_md() {
        let out = render_skill(
            &skill(ASK_BODY),
            &flat_ctx(&project(), &AGENTS_MD, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(!out.contains("AskUserQuestion"));
        // agents-md has no question primitive → uses the prose fallback verbatim.
        assert!(
            out.contains("Ask the user explicitly before any destructive action."),
            "got: {out}"
        );
    }

    #[test]
    fn ask_macro_degrades_in_claude_subagent_when_flagged() {
        // Claude's AskUserQuestion is not available to subagents, so the macro must NOT
        // name the tool when rendered in a subagent body flagged `subagent=true`.
        let body = "{{ ask(\"Pick one\", subagent=true) }}";
        let out = render_agent(
            &agent(body),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(
            !out.contains("AskUserQuestion"),
            "subagent must degrade, got: {out}"
        );
        assert!(out.contains("Pick one"));
    }

    #[test]
    fn ask_macro_autodetects_subagent_context() {
        // minijinja shares the render context with imported macros, so `agent is defined`
        // inside the macro sees the render `agent`. An agent body therefore auto-degrades
        // (no explicit `subagent=true` needed) where the host's question tool is unavailable
        // to subagents — Claude here. The skill test above confirms the inverse: a skill
        // render (no `agent` in context) names the tool.
        let body = "{{ ask(\"Pick one\") }}";
        let out = render_agent(
            &agent(body),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(
            !out.contains("AskUserQuestion"),
            "agent body should auto-degrade, got: {out}"
        );
        assert!(out.contains("Pick one"));
    }

    /// Render a subagent body on `host` with the shared fixtures.
    fn render_agent_on(body: &str, host: &HostCapabilities) -> Result<String, WeftError> {
        render_agent(
            &agent(body),
            &flat_ctx(&project(), host, &BTreeMap::new(), Path::new(".")),
        )
    }

    #[test]
    fn plugin_markdown_unknown_function_keeps_template_location() {
        let tree = crate::plugin::test_support::Tree::new("plugin-markdown-location", "");
        let loaded = tree.load().unwrap();
        let params = ParamValues::new();
        let ctx = RenderCtx::for_unit(loaded.units()[0], &CLAUDE_CODE, &params);
        let path = loaded.root.join("guide.md");
        let file = CompanionFile {
            authored: path.clone(),
            target: path.clone(),
        };
        std::fs::write(&path, "First line.\n{{ misspelled() }}\n").unwrap();
        let Err(WeftError::Render { source, .. }) = render_plugin_markdown(&file, &ctx) else {
            panic!("expected a template render error");
        };
        assert_eq!(source.kind(), ErrorKind::UnknownFunction);
        assert_eq!(source.line(), Some(2));
        assert!(source.detail().unwrap().contains("misspelled"));
    }

    #[test]
    fn top_level_flag_rules_serialize_their_key_and_emitted_name_into_field_map() {
        // ADR-0015 M-a keeps the flag rule as data a template can read; pin the serde shape
        // `canonical.top_level_flag.key` rather than only the emitted names.
        let body = "{% for rule in host.kind.field_map %}\
            {% if rule.canonical.top_level_flag is defined %}\
            {{ rule.canonical.top_level_flag.key }}={{ rule.emitted }};\
            {% endif %}{% endfor %}";
        let out = render_agent_on(body, &CLAUDE_CODE).unwrap();
        assert_eq!(out, "readonly=disallowedTools;is_background=background;");
    }

    #[test]
    fn omitted_on_purpose_is_invisible_to_templates() {
        // The opencode subagent cell is the one with a non-empty list, so a leak would show
        // here; the sibling `disposition` render proves `host.kind` itself resolves.
        assert_eq!(
            render_agent_on("{{ host.kind.disposition }}", &OPENCODE).unwrap(),
            "native",
        );
        assert!(
            render_agent_on("{{ host.kind.omitted_on_purpose }}", &OPENCODE).is_err(),
            "omitted_on_purpose is serde-skipped, so strict undefined must reject it",
        );
    }

    #[test]
    fn ask_macro_importless_emits_structured_tool() {
        let out = render_skill(
            &skill(ASK_BODY),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(out.contains("AskUserQuestion"), "got: {out}");
        assert!(out.contains("Pick one"));
        assert!(out.contains("options: a, b"));
    }

    #[test]
    fn ask_macro_importless_uses_non_blocking_phrasing() {
        let out = render_skill(
            &skill(ASK_BODY),
            &flat_ctx(&project(), &CURSOR, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(!out.contains("AskUserQuestion"));
        assert!(out.contains("ask question tool"));
        assert!(out.contains("keep working"));
    }

    #[test]
    fn ask_macro_importless_falls_back_to_prose() {
        let out = render_skill(
            &skill(ASK_BODY),
            &flat_ctx(&project(), &AGENTS_MD, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(!out.contains("AskUserQuestion"));
        assert!(
            out.contains("Ask the user explicitly before any destructive action."),
            "got: {out}"
        );
    }

    #[test]
    fn ask_macro_double_import_coexists() {
        // A skill body that already carries the explicit import must render correctly even though
        // the compiler also auto-prepends it. minijinja must tolerate the duplicate.
        let body = "{% from \"weaft/ask.j2\" import ask %}\n{{ ask(\"Pick one\") }}";
        let out = render_skill(
            &skill(body),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(out.contains("AskUserQuestion"), "got: {out}");
        assert!(out.contains("Pick one"));
    }

    mod companion_contract {
        use super::super::{
            Artifact, CompanionRender, HostCapabilities, RenderCtx, WeftError, render,
            render_companion,
        };
        use crate::companions::discover;
        use crate::params::ParamValues;
        use crate::plugin::test_support::Tree;
        use minijinja::ErrorKind;
        use std::error::Error;
        use std::fmt::Write as _;
        use weaft_hosts::capability::{CLAUDE_CODE, CODEX, known_ids};

        const ANNOTATED: &str = concat!(
            "---\nwhen: params.unavailable\n---\n",
            "{% macro marker() %}macro reached{% endmacro %}\n",
            "{% block content %}base reached{% endblock %}\n",
        );

        fn render_loaded(
            tag: &str,
            body: &str,
            target: &str,
            host: &HostCapabilities,
        ) -> Result<String, WeftError> {
            let tree = Tree::new(tag, "");
            tree.file(
                "skills/translate/SKILL.md",
                &format!("---\nname: translate\ndescription: Translate.\n---\n{body}"),
            )
            .file("skills/translate/phases/annotated.md", target);
            let project = tree.load().unwrap();
            let unit = project.units()[0];
            let owner: &Artifact = unit.skills().next().unwrap();
            render(owner, &RenderCtx::for_unit(unit, host, &ParamValues::new()))
        }

        #[test]
        fn public_render_rejects_directory_skill_variant() {
            let tree = Tree::new("public-render-variant", "");
            tree.file(
                "skills/translate/SKILL.md",
                "---\nname: translate\ndescription: Translate.\n---\n{% include 'run##codex.sh' %}",
            )
            .file("skills/translate/run##codex.sh", "Raw {{ host.id }}");
            let project = tree.load().unwrap();
            let unit = project.units()[0];
            let owner = unit.skills().next().unwrap();
            let params = ParamValues::new();
            let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
            let error = render(owner, &ctx).unwrap_err();
            assert!(super::super::is_raw_variant_include(&error), "{error}");
        }

        fn error_chain(error: &dyn Error) -> String {
            let mut message = error.to_string();
            let mut cause = error.source();
            while let Some(error) = cause {
                write!(message, "\n{error}").expect("writing to a String cannot fail");
                cause = error.source();
            }
            message
        }

        #[test]
        fn reached_literal_include_rejects_when_even_after_import_of_same_template() {
            let error = render_loaded(
                "companion-literal-reached-after-import",
                concat!(
                    "{% import 'phases/annotated.md' as a %}",
                    "{{ a.marker() }}",
                    "{% include 'phases/annotated.md' %}",
                ),
                ANNOTATED,
                &CODEX,
            )
            .unwrap_err();
            assert!(matches!(&error, WeftError::Render { .. }));
            let message = error_chain(&error);
            assert!(message.contains("phases/annotated.md"), "{message}");
            assert!(message.contains("when"), "{message}");
            assert!(message.contains("{% if"), "{message}");
        }

        #[test]
        fn reached_dynamic_include_rejects_when_and_names_caller_guard() {
            let error = render_loaded(
                "companion-dynamic-reached",
                "{% set target = 'phases/annotated.md' %}{% include target %}",
                ANNOTATED,
                &CLAUDE_CODE,
            )
            .unwrap_err();
            assert!(matches!(&error, WeftError::Render { .. }));
            let message = error_chain(&error);
            assert!(message.contains("phases/annotated.md"), "{message}");
            assert!(message.contains("when"), "{message}");
            assert!(message.contains("{% if"), "{message}");
        }

        #[test]
        fn include_guards_numeric_operands_adjacent_to_modifiers() {
            let body = "{% include 'phases/annotated.md' if true else 1ignore missing %}";
            assert_eq!(
                render_loaded(
                    "companion-adjacent-numeric-ordinary",
                    body,
                    "Ordinary",
                    &CODEX
                )
                .unwrap(),
                "Ordinary"
            );
            let error = render_loaded(
                "companion-adjacent-numeric-annotated",
                body,
                ANNOTATED,
                &CODEX,
            )
            .unwrap_err();
            let message = error_chain(&error);
            assert!(message.contains("phases/annotated.md"), "{message}");
            assert!(message.contains("{% if"), "{message}");
            assert_eq!(
                render_loaded(
                    "companion-adjacent-numeric-missing",
                    "{% include 'missing' ~ 1ignore missing %}",
                    ANNOTATED,
                    &CODEX,
                )
                .unwrap(),
                ""
            );
        }

        #[test]
        fn include_leaves_modifiers_embedded_in_identifiers_invalid() {
            for body in [
                "{% include phase1ignore missing %}",
                "{% include phase1with context %}",
            ] {
                let Err(WeftError::Render { source, .. }) =
                    render_loaded("companion-adjacent-identifier-invalid", body, "", &CODEX)
                else {
                    panic!("expected a syntax error for {body}");
                };
                assert_eq!(source.kind(), ErrorKind::SyntaxError, "{source}");
            }
        }

        #[test]
        fn dead_include_stays_unloaded_but_executed_import_from_and_extends_work() {
            for (tag, body, expected) in [
                (
                    "companion-annotated-import",
                    concat!(
                        "{% if false %}{% include 'phases/annotated.md' %}{% endif %}",
                        "{% import 'phases/annotated.md' as a %}{{ a.marker() }}\n",
                    ),
                    "macro reached\n",
                ),
                (
                    "companion-annotated-from",
                    "{% from 'phases/annotated.md' import marker %}{{ marker() }}\n",
                    "macro reached\n",
                ),
                (
                    "companion-annotated-extends",
                    concat!(
                        "{% extends 'phases/annotated.md' %}",
                        "{% block content %}child reached{% endblock %}",
                    ),
                    "---\nwhen: params.unavailable\n---\n\nchild reached\n",
                ),
            ] {
                assert_eq!(
                    render_loaded(tag, body, ANNOTATED, &CODEX).unwrap(),
                    expected
                );
            }

            let malformed = "{% broken";
            assert_eq!(
                render_loaded(
                    "companion-unloaded-malformed",
                    "start{% if false %}{% include 'phases/annotated.md' %}{% endif %}\n",
                    malformed,
                    &CODEX,
                )
                .unwrap(),
                "start\n"
            );
        }

        #[test]
        fn ordinary_includes_keep_yaml_and_prose_fences() {
            for (tag, source, expected) in [
                (
                    "companion-legacy-yaml",
                    "---\nname: legacy\n---\nhello {{ host.id }}\n",
                    "---\nname: legacy\n---\nhello codex\n",
                ),
                (
                    "companion-legacy-prose",
                    "---\nwhen: a prose line with no closing fence\n{{ host.id }}\n",
                    "---\nwhen: a prose line with no closing fence\ncodex\n",
                ),
            ] {
                let body = "{% include 'phases/annotated.md' %}";
                assert_eq!(render_loaded(tag, body, source, &CODEX).unwrap(), expected);
            }
        }

        #[test]
        fn companion_and_reached_templates_use_lf_before_capture() {
            let tree = Tree::collection("companion-crlf-capture", "");
            tree.prose("plugins/alpha/skills/translate/SKILL.md")
                .file(
                    "plugins/alpha/skills/translate/reference.md",
                    concat!(
                        "---\r\nwhen: 'true'\r\n---\r\n\r\n",
                        "{% set phase %}{% include\r\n'phases/step.md' %}{% endset %}",
                        "{{ phase | length }}\r\n",
                    ),
                )
                .file(
                    "plugins/alpha/skills/translate/phases/step.md",
                    "Phase\r\n{% include 'fragments/tail.md' %}",
                )
                .file("fragments/tail.md", "Tail\r\n");
            let project = tree.load().unwrap();
            let unit = project.units()[1];
            let owner = unit.skills().next().unwrap();
            let discovery = discover(owner, unit).unwrap();
            let candidate = discovery
                .variants
                .select(CODEX.id)
                .find(|(path, _)| *path == std::path::Path::new("reference.md"))
                .and_then(|(_, file)| file)
                .unwrap();
            let params = ParamValues::new();
            let context = RenderCtx::for_unit(unit, &CODEX, &params);
            let CompanionRender::Emitted { bytes, .. } =
                render_companion(owner, candidate, &context).unwrap()
            else {
                panic!("the true companion should render");
            };
            assert_eq!(bytes, b"\n11\n");
        }

        #[test]
        fn host_is_in_body_matches_any_host_and_validates_all_arguments() {
            let body = r#"{{ host_is("claude-code", "codex") }}/{{ host_is("claude-code") }}"#;
            assert_eq!(
                render_loaded("companion-host-is-body", body, "", &CODEX).unwrap(),
                "true/false"
            );

            let body = r#"{{ host_is("codex", "codx") }}"#;
            let error = render_loaded("companion-host-is-unknown", body, "", &CODEX).unwrap_err();
            let message = error_chain(&error);
            assert!(message.contains("codx"), "{message}");
            for id in known_ids() {
                assert!(message.contains(id), "missing {id} in {message}");
            }
        }

        #[test]
        fn ordinary_missing_include_retains_artifact_code_and_cause() {
            let error = render_loaded(
                "companion-ordinary-missing-include",
                "{% include 'references/missing-pattern.md' %}",
                "",
                &CLAUDE_CODE,
            )
            .unwrap_err();
            assert_eq!(
                miette::Diagnostic::code(&error).unwrap().to_string(),
                "weaft::compile::render"
            );
            let WeftError::Render {
                artifact, source, ..
            } = error
            else {
                panic!("unexpected missing-include error: {error:?}");
            };
            assert_eq!(artifact, "translate");
            assert_eq!(source.kind(), ErrorKind::TemplateNotFound);
            assert!(source.to_string().contains("references/missing-pattern.md"));
        }
    }

    // BEGIN SGO-175 TEMPLATE IMPORTS TESTS
    #[test]
    fn project_view_omits_template_imports() {
        let info: ProjectInfo = yaml_serde::from_str(
            "name: proj\nversion: 0.1.0\ntemplate_imports:\n  - {from: fragments/a.j2, names: [helper]}\n",
        )
        .unwrap();
        // The manifest keeps the declaration; only the template view hides it.
        let manifest = yaml_serde::to_string(&info).unwrap();
        assert!(manifest.contains("template_imports"), "{manifest}");
        let view = project_view(&info);
        assert!(view.get_attr("template_imports").unwrap().is_undefined());
        assert_eq!(view.get_attr("name").unwrap().as_str(), Some("proj"));
    }
    // END SGO-175 TEMPLATE IMPORTS TESTS
}

/// Kind-scoped template context: host-wide facts plus `host.kind.*` cell facts plus
/// `host.supports.<kind>` booleans.
///
/// Pins the `HostView` render-context surface: host-wide `{{ host.* }}` fields stay addressable,
/// the artifact's kind cell is exposed as `host.kind.disposition` / `host.kind.format`, and
/// `host.supports.<kind>` is true exactly when that kind's disposition is not `Drop`.
/// Strict-undefined applies, so `host.kind.<typo>` is a hard render error. Tests go through the
/// public `render_skill`/`render_agent` entry points and assert rendered output.
#[cfg(test)]
mod v2_kind_scoped_context_tests {
    use super::*;
    use crate::ir::{SkillMeta, Targets};
    use std::collections::BTreeMap;
    use weaft_hosts::capability::{AGENTS_MD, CLAUDE_CODE, HostCapabilities};

    fn skill(body: &str) -> Skill {
        Skill {
            frontmatter: SkillMeta {
                name: "demo".into(),
                description: "d".into(),
                targets: Targets::default(),
            },
            body: body.into(),
            source_path: "demo.md".into(),
        }
    }

    fn project() -> ProjectInfo {
        ProjectInfo {
            name: "proj".into(),
            version: "0.1.0".into(),
            description: String::new(),
            meta: Default::default(),
            targets: Targets::default(),
            parameters: BTreeMap::new(),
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

    /// Render a skill body against a host, returning the rendered string (panics on error).
    /// Used where a successful render is expected so the assertion is on the output text.
    fn render(body: &str, host: &HostCapabilities) -> String {
        render_skill(
            &skill(body),
            &flat_ctx(&project(), host, &BTreeMap::new(), Path::new(".")),
        )
        .expect("render must succeed")
    }

    #[test]
    fn host_wide_fact_still_resolves() {
        // Regression: host-wide facts remain addressable as `host.<field>` independently of the
        // kind sub-object (C-TEMPLATE-CONTEXT). The HostView must flatten the host fields.
        let out = render("{{ host.display_name }}", &CLAUDE_CODE);
        assert_eq!(out, "Claude Code");
    }

    #[test]
    fn kind_scoped_disposition_resolves_to_the_artifacts_cell() {
        // `host.kind.disposition` must resolve to the cell for the artifact being rendered (a
        // Skill here). Claude's Skill cell is Native, which serializes snake_case to "native"
        // (every capability enum uses `rename_all = "snake_case"`).
        let out = render("{{ host.kind.disposition }}", &CLAUDE_CODE);
        assert_eq!(
            out, "native",
            "host.kind.disposition must be the rendered Skill cell's disposition for claude",
        );
    }

    #[test]
    fn kind_scoped_format_resolves_to_the_artifacts_cell() {
        // The other kind-scoped fact: `host.kind.format` is the cell's SerFormat. Claude's Skill
        // cell is YamlFrontmatterMarkdown → snake_case "yaml_frontmatter_markdown".
        let out = render("{{ host.kind.format }}", &CLAUDE_CODE);
        assert_eq!(
            out, "yaml_frontmatter_markdown",
            "host.kind.format must be the rendered cell's serialization format",
        );
    }

    #[test]
    fn supports_query_is_true_for_a_natively_supported_kind() {
        // C-TEMPLATE-CONTEXT: a template MUST be able to query whether a host supports a kind.
        // claude-code represents subagents natively → host.supports.subagent is true.
        let out = render(
            "{% if host.supports.subagent %}YES{% else %}NO{% endif %}",
            &CLAUDE_CODE,
        );
        assert_eq!(
            out, "YES",
            "claude-code supports subagents → host.supports.subagent true"
        );
    }

    #[test]
    fn supports_query_is_false_for_a_dropped_kind() {
        // agents-md has no subagent primitive (its Subagent cell is Drop) → the support query is
        // false. This is the disposition != Drop derivation made template-visible.
        let out = render(
            "{% if host.supports.subagent %}YES{% else %}NO{% endif %}",
            &AGENTS_MD,
        );
        assert_eq!(
            out, "NO",
            "agents-md drops subagents → host.supports.subagent false"
        );
    }

    #[test]
    fn unknown_kind_scoped_field_is_a_hard_render_error_while_real_ones_resolve() {
        // Strict-undefined must apply to the kind sub-object specifically: a *real* kind-scoped
        // field (`host.kind.disposition`) renders, while a typo'd sibling (`host.kind.nonexistent`)
        // is a hard error — not silent empty output. Pinning both in one test keeps the typo check
        // meaningful: it can't pass trivially because `host.kind` is wholly undefined.
        let ok = render_skill(
            &skill("{{ host.kind.disposition }}"),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        );
        assert!(
            ok.is_ok(),
            "a real kind-scoped field (host.kind.disposition) must resolve",
        );

        let typo = render_skill(
            &skill("{{ host.kind.nonexistent }}"),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        );
        assert!(
            typo.is_err(),
            "host.kind.nonexistent must be a hard render error under UndefinedBehavior::Strict",
        );
    }
}

/// ADR-0007: per-skill `loader_root` derivation + `fragments/` pre-registration.
///
/// These tests cover the loader-root machinery:
/// - `skill_loader_root(source_path, project_root)` — the single, per-skill detection point:
///   a `SKILL.md` source resolves to its own directory; anything else to `project_root` (ADR §2);
/// - directory-skill includes resolve relative to the skill dir (`{% include "phases/..." %}`),
///   while `{% include "fragments/..." %}` resolves via the project-root named-template table for
///   BOTH forms (ADR §4);
/// - a missing include is a hard render error (ADR §5, no silent fallback);
/// - a project with no `fragments/` dir still builds an environment (ADR §4).
///
/// The render tests build an in-memory `Skill` whose `source_path` points into a temp dir holding
/// the `phases/`/`fragments/` files, then call the public `render_skill`.
#[cfg(test)]
mod skill_dir_loader_tests {
    use super::*;
    use crate::ir::{Skill, SkillMeta, Targets};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;
    use weaft_hosts::capability::CLAUDE_CODE;

    fn project() -> ProjectInfo {
        ProjectInfo {
            name: "proj".into(),
            version: "0.1.0".into(),
            description: String::new(),
            meta: Default::default(),
            targets: Targets::default(),
            parameters: BTreeMap::new(),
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

    /// A `Skill` named `name` with the given body and `source_path`. The `source_path` is what
    /// `render_skill` keys on to derive the per-skill loader root (`file_name` == "SKILL.md").
    fn skill_at(name: &str, body: &str, source_path: PathBuf) -> Skill {
        Skill {
            frontmatter: SkillMeta {
                name: name.into(),
                description: "d".into(),
                targets: Targets::default(),
            },
            body: body.into(),
            source_path,
        }
    }

    /// A fresh, empty temp project root unique to `(tag, pid)`, removed first so a crashed re-run
    /// starts clean. The caller writes `skills/`, `fragments/`, etc. beneath it.
    fn fresh_root(tag: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("weaft-loaderroot-{}-{}", tag, std::process::id()));
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(&root).expect("create temp project root");
        root
    }

    /// Write `relative` under `root`, creating parent folders as needed.
    fn write_under(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create folder");
        }
        fs::write(&path, contents).expect("write file");
    }

    #[test]
    fn flat_skill_loader_root_is_project_root() {
        // ADR §2: a flat skill source (`skills/x.md`) must resolve its loader root to the project
        // root, leaving flat-skill include behavior unchanged.
        let root = skill_loader_root(Path::new("skills/x.md"), Path::new("/root"));
        assert_eq!(
            root,
            Path::new("/root"),
            "a flat skill's loader root must be the project root",
        );
    }

    #[test]
    fn directory_skill_loader_root_is_skill_dir() {
        // ADR §2: a directory skill source (`skills/x/SKILL.md`) must resolve its loader root to
        // the skill's own directory (`skills/x`), so its relative includes resolve locally.
        let root = skill_loader_root(Path::new("skills/x/SKILL.md"), Path::new("/root"));
        assert_eq!(
            root,
            Path::new("skills/x"),
            "a directory skill's loader root must be its own SKILL.md parent directory",
        );
    }

    #[test]
    fn fragment_include_resolves_for_directory_skill() {
        // ADR §4: a directory skill rooted at `skills/greeter/` must still resolve a
        // `{% include "fragments/note.md" %}` via the project-root named-template table — even
        // though `fragments/` is not under the skill's loader root.
        let root = fresh_root("dir-fragment");
        write_under(&root, "fragments/note.md", "FRAGMENT");
        write_under(
            &root,
            "skills/greeter/SKILL.md",
            "---\nname: greeter\ndescription: d.\n---\nbody",
        );

        let skill = skill_at(
            "greeter",
            "{% include \"fragments/note.md\" %}",
            root.join("skills/greeter/SKILL.md"),
        );
        let out = render_skill(
            &skill,
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
        )
        .expect("a directory skill including a project-root fragment must render");
        assert!(
            out.contains("FRAGMENT"),
            "the project-root fragment must resolve for a directory skill; got: {out:?}",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn directory_skill_relative_include_resolves_from_skill_dir() {
        // ADR §2/§4: a directory skill's relative include (`{% include "phases/intro.md" %}`) must
        // resolve from its own directory (loader root = skill dir), rendering the phase content.
        let root = fresh_root("dir-relative");
        write_under(&root, "skills/greeter/phases/intro.md", "PHASE_CONTENT");
        write_under(
            &root,
            "skills/greeter/SKILL.md",
            "---\nname: greeter\ndescription: d.\n---\nbody",
        );

        let skill = skill_at(
            "greeter",
            "{% include \"phases/intro.md\" %}",
            root.join("skills/greeter/SKILL.md"),
        );
        let out = render_skill(
            &skill,
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
        )
        .expect("a directory skill's relative phase include must render");
        assert!(
            out.contains("PHASE_CONTENT"),
            "the relative phase include must resolve from the skill dir; got: {out:?}",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn flat_skill_fragment_render_is_byte_identical() {
        // Regression anchor (ADR §4, §11): a flat skill whose body is exactly the fragment include
        // must render to the fragment content verbatim. The auto-prepended `ASK_IMPORT` is a
        // `{%- -%}`-trimmed import that renders to empty, so the output equals the fragment body
        // byte-for-byte. The fragment content is static (no `{{ host.* }}`) so the expected string
        // is unambiguous. This pins byte-identity of flat-skill output (the named-table is built from
        // the same project-root file the loader served).
        let root = fresh_root("flat-byte-identical");
        let fragment = "shared footer line\n";
        write_under(&root, "fragments/footer.md.j2", fragment);

        let skill = skill_at(
            "safe",
            "{% include \"fragments/footer.md.j2\" %}",
            root.join("skills/safe.md"),
        );
        let out = render_skill(
            &skill,
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
        )
        .expect("a flat skill including a project-root fragment must render");
        assert_eq!(
            out, fragment,
            "a flat skill's fragment render must be byte-identical to the fragment content",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn missing_include_is_hard_render_error() {
        // ADR §5: a directory skill including a non-existent `phases/nonexistent.md` (no phases/
        // dir at all) must be a hard render error under UndefinedBehavior::Strict — never silent
        // fallback or empty content.
        let root = fresh_root("missing-include");
        write_under(
            &root,
            "skills/greeter/SKILL.md",
            "---\nname: greeter\ndescription: d.\n---\nbody",
        );

        let skill = skill_at(
            "greeter",
            "{% include \"phases/nonexistent.md\" %}",
            root.join("skills/greeter/SKILL.md"),
        );
        let result = render_skill(
            &skill,
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
        );
        assert!(
            matches!(result, Err(WeftError::Render { .. })),
            "a missing include must be a hard WeftError::Render, not silent fallback; got: {result:?}",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn environment_missing_fragments_dir_is_ok() {
        // ADR §4: a project with NO `fragments/` directory must still build an environment — a
        // simple body (no includes) renders without error.
        let root = fresh_root("no-fragments");
        write_under(
            &root,
            "skills/greeter/SKILL.md",
            "---\nname: greeter\ndescription: d.\n---\nbody",
        );

        let skill = skill_at(
            "greeter",
            "just plain body text",
            root.join("skills/greeter/SKILL.md"),
        );
        let out = render_skill(
            &skill,
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), &root),
        )
        .expect("a project with no fragments/ dir must still render a no-include body");
        assert_eq!(out, "just plain body text");

        drop(fs::remove_dir_all(&root));
    }
}

/// Per-unit render context: `{{ plugin.* }}` only inside plugin units, `{{ project.* }}` is the
/// whole project, flat sources load from the plugin directory and fragments from the project root.
#[cfg(test)]
mod unit_context_tests {
    use super::*;
    use crate::ir::Unit;
    use crate::plugin::test_support::{Tree, collection_project, prose};
    use std::path::PathBuf;
    use weaft_hosts::capability::CLAUDE_CODE;

    fn render_in(unit: Unit<'_>, artifact: &Artifact) -> Result<String, WeftError> {
        let params = ParamValues::new();
        render(artifact, &RenderCtx::for_unit(unit, &CLAUDE_CODE, &params))
    }

    #[test]
    fn plugin_var_in_plugin_unit() {
        let skill = prose(
            ArtifactKind::Skill,
            "s",
            "",
            "{{ plugin.name }}/{{ plugin.version }}/{{ plugin.description }}",
        );
        let mut project = collection_project(Path::new("/r"), &[("alpha", vec![skill.clone()])]);
        let manifest = &mut project.collection.as_mut().unwrap().plugins[0].manifest;
        manifest.description = Some("Alpha tools.".into());
        manifest.version = Some("1.0.0".into());
        let unit = project.units()[1];
        assert_eq!(render_in(unit, &skill).unwrap(), "alpha/1.0.0/Alpha tools.");
    }

    #[test]
    fn plugin_var_absent_in_flat_project() {
        let tree = Tree::new("flat-plugin-var", "plugin:\n  name: x\n");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let probe = prose(ArtifactKind::Skill, "s", "", "{{ plugin.name }}");
        assert!(
            matches!(render_in(unit, &probe), Err(WeftError::Render { .. })),
            "a flat project has no `plugin` template variable"
        );
        let name = prose(ArtifactKind::Skill, "s", "", "{{ project.name }}");
        assert_eq!(render_in(unit, &name).unwrap(), "d");
    }

    #[test]
    fn project_var_is_whole_project_inside_plugin() {
        let skill = prose(ArtifactKind::Skill, "s", "", "{{ project.name }}");
        let project = collection_project(Path::new("/r"), &[("alpha", vec![skill.clone()])]);
        assert_eq!(render_in(project.units()[1], &skill).unwrap(), "fx");
    }

    #[test]
    fn plugin_flat_source_loader_root_is_plugin_dir() {
        let tree = Tree::collection("loader-root", "");
        tree.file(
            "plugins/alpha/agents/a.md",
            "---\nname: a\ndescription: A.\n---\n{% include \"partials/x.md\" %}\n",
        )
        .file("plugins/alpha/partials/x.md", "ALPHA PARTIAL")
        .file(
            "plugins/beta/agents/b.md",
            "---\nname: b\ndescription: B.\n---\n{% include \"partials/y.md\" %}\n",
        )
        .file("partials/y.md", "ROOT PARTIAL");
        let project = tree.load().unwrap();
        let units = project.units();
        let (alpha, beta) = (units[1], units[2]);
        let out = render_in(alpha, &alpha.artifacts()[0]).unwrap();
        assert!(out.contains("ALPHA PARTIAL"), "got: {out:?}");
        assert!(
            matches!(
                render_in(beta, &beta.artifacts()[0]),
                Err(WeftError::Render { .. })
            ),
            "a plugin's flat sources must not load from the project root"
        );
    }

    #[test]
    fn fragments_resolve_from_project_root_in_plugins() {
        let tree = Tree::collection("plugin-fragments", "");
        tree.file("fragments/footer.md.j2", "FOOTER\n").file(
            "plugins/alpha/skills/s/SKILL.md",
            "---\nname: s\ndescription: S.\n---\n{% include \"fragments/footer.md.j2\" %}\n",
        );
        let project = tree.load().unwrap();
        let alpha = project.units()[1];
        let skill = &alpha.artifacts()[0];
        assert_eq!(
            skill.source_path,
            PathBuf::from(tree.root()).join("plugins/alpha/skills/s/SKILL.md")
        );
        assert!(render_in(alpha, skill).unwrap().contains("FOOTER"));
    }
}
