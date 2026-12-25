//! `read_companion(path)` (ADR-0047): refer to a companion where the skill's companions ship, and
//! copy its rendered text everywhere else.

use crate::companions::{
    CompanionCandidate, CompanionDiscovery, CompanionFinding, SourceDiscovery,
};
use crate::compile::{CompanionTemplate, RenderCtx, check_standalone_markdown, condition_holds};
use crate::diag::WeftError;
use crate::ir::Artifact;
use crate::operations::{check_name, invalid};
use crate::pipeline::resolve::resolve;
use crate::source_text::frontmatter::companion_header;
use minijinja::{Error, ErrorKind, State, Value};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use weaft_hosts::capability::HostCapabilities;

/// The owning `SKILL.md` and the skill-relative path of a copied companion.
type CopyKey = (PathBuf, String);

/// Companions copied into skill bodies during a render, with the finding each one raised.
#[derive(Debug, Clone, Default)]
pub(crate) struct CopiedCompanions(Arc<Mutex<BTreeMap<CopyKey, Option<CompanionFinding>>>>);

impl CopiedCompanions {
    fn record(&self, owner: &Path, path: &str, finding: Option<CompanionFinding>) {
        let key = (owner.to_path_buf(), path.to_owned());
        self.0
            .lock()
            .expect("copied companions poisoned")
            .insert(key, finding);
    }

    pub(crate) fn take(&self, owner: &Path) -> Vec<Option<CompanionFinding>> {
        let mut copied = self.0.lock().expect("copied companions poisoned");
        let all = std::mem::take(&mut *copied);
        let (own, rest): (BTreeMap<_, _>, _) =
            all.into_iter().partition(|((skill, _), _)| skill == owner);
        *copied = rest;
        own.into_values().collect()
    }
}

/// What a directory skill's templates need to reach its companions. Files are discovered on the
/// first call, so a skill that never calls the operation pays nothing and cannot fail here.
pub(crate) struct CompanionReader {
    owner: Artifact,
    ships: bool,
    host: HostCapabilities,
    sources: SourceDiscovery,
    project_root: PathBuf,
    source_dir: PathBuf,
    contained: bool,
    declared: Vec<String>,
    template: CompanionTemplate,
    params: Value,
    discovery: OnceLock<Result<CompanionDiscovery, String>>,
    open: Mutex<Vec<String>>,
    copied: CopiedCompanions,
}

impl CompanionReader {
    /// `None` unless `owner` is a directory skill.
    pub(crate) fn new(
        owner: &Artifact,
        ctx: &RenderCtx<'_>,
        template: CompanionTemplate,
    ) -> Option<Arc<Self>> {
        if owner.source_path.file_name() != Some(OsStr::new("SKILL.md")) {
            return None;
        }
        Some(Arc::new(Self {
            owner: owner.clone(),
            ships: resolve(owner, ctx.host, ctx.scope).ships_companions(ctx.host),
            host: ctx.host.clone(),
            sources: ctx.sources().clone(),
            project_root: ctx.project_root.to_path_buf(),
            source_dir: ctx.source_dir.to_path_buf(),
            contained: ctx.project.plugins_dir.is_some(),
            declared: crate::companions::declared_fragments(ctx.project),
            template,
            params: Value::from_serialize(ctx.params),
            discovery: OnceLock::new(),
            open: Mutex::default(),
            copied: ctx.copied.clone(),
        }))
    }

    pub(crate) fn ships(&self) -> bool {
        self.ships
    }

    /// The text a `read_companion(path)` call leaves in the skill.
    pub(crate) fn read(&self, state: &State<'_, '_>, path: &str) -> Result<String, Error> {
        let candidate = self.find(path)?;
        let fail = |error| self.nested(path, error);
        check_standalone_markdown(
            &candidate.file,
            (&self.sources, &self.project_root, self.host.id),
        )
        .map_err(fail)?;
        let bytes = candidate.read_bytes().map_err(fail)?;
        let source = std::str::from_utf8(&bytes)
            .map_err(|_| self.fail(&format!("companion `{path}` is not UTF-8")))?;
        let (when, body) = companion_header(&candidate.source_path, source).map_err(fail)?;
        let label = format!("{}/{path}", self.owner.frontmatter.name);
        if let Some(when) = when {
            if !condition_holds(&self.host, &label, &when, &self.params).map_err(fail)? {
                return Err(self.fail(&format!(
                    "companion `{path}` is left out by `when: {when}`; put the call behind the same condition"
                )));
            }
        }
        if self.ships {
            return Ok(format!("Read `{path}` in this skill's directory."));
        }
        self.enter(path)?;
        let rendered = self
            .template
            .render(state.env(), (self.host.id, &label), body);
        self.open.lock().expect("open companions poisoned").pop();
        let (text, finding) = rendered.map_err(fail)?;
        self.copied.record(&self.owner.source_path, path, finding);
        Ok(text.strip_suffix('\n').map(str::to_owned).unwrap_or(text))
    }

    fn find(&self, path: &str) -> Result<&CompanionCandidate, Error> {
        check_name("asset", path).map_err(|_| {
            self.fail(&format!(
                "`{path}` is not a path inside the skill's directory"
            ))
        })?;
        let discovery = self
            .discovery
            .get_or_init(|| {
                self.sources
                    .skill_companions(
                        &self.owner,
                        (&self.project_root, &self.source_dir),
                        (self.contained, &self.declared),
                    )
                    .map_err(|error| match error {
                        WeftError::Read { path, source } => {
                            format!("{}: {source}", path.display())
                        },
                        error => error.to_string(),
                    })
            })
            .as_ref()
            .map_err(|error| self.fail(&format!("cannot list this skill's companions: {error}")))?;
        let logical = Path::new(path);
        if self.is_included(discovery, logical) {
            return Err(self.fail(&format!(
                "`{path}` is also the target of an `{{% include %}}`, so it doesn't ship; use one of the two for every use of this file"
            )));
        }
        let family = discovery.variants.family(logical).ok_or_else(|| {
            self.fail(&format!(
                "no companion `{path}` in skill `{}`",
                self.owner.frontmatter.name
            ))
        })?;
        if !crate::variants::markdown(logical) {
            return Err(self.fail(&format!("companion `{path}` is not a Markdown file")));
        }
        crate::variants::variant_for_host(family, self.host.id)
            .ok_or_else(|| self.fail(&format!("companion `{path}` has no variant for this host")))
    }

    fn is_included(&self, discovery: &CompanionDiscovery, path: &Path) -> bool {
        discovery
            .include_only_markdown
            .iter()
            .filter_map(|file| self.sources.logical_path(&file.authored))
            .any(|logical| logical == path)
    }

    fn enter(&self, path: &str) -> Result<(), Error> {
        let mut open = self.open.lock().expect("open companions poisoned");
        if let Some(start) = open.iter().position(|parent| parent == path) {
            let chain = open[start..].join(" -> ");
            return Err(self.fail(&format!("companions read each other: {chain} -> {path}")));
        }
        open.push(path.to_owned());
        Ok(())
    }

    fn fail(&self, message: &str) -> Error {
        invalid(format!("{}: {message}", self.host.id))
    }

    /// Unwraps the render error so the skill's own diagnostic carries the companion's cause.
    fn nested(&self, path: &str, error: WeftError) -> Error {
        let context = format!("{}: in companion `{path}`", self.host.id);
        match error {
            WeftError::Render { source, .. } => {
                Error::new(ErrorKind::InvalidOperation, format!("{context}: {source}"))
                    .with_source(*source)
            },
            error => Error::new(ErrorKind::InvalidOperation, format!("{context}: {error}"))
                .with_source(error),
        }
    }
}
