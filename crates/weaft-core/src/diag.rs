//! Error and diagnostic types.
//!
//! Hard failures use [`WeftError`] (a `thiserror` + `miette::Diagnostic` enum). Lint
//! findings, which are collected rather than thrown, use the lighter [`Diagnostic`]
//! struct with a [`Severity`].

use crate::ir::Artifact;
use miette::SourceSpan;
use std::fmt;
use std::path::{Path, PathBuf};
use thiserror::Error;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{Owner, Rule};

/// A hard error that aborts the current operation.
#[derive(Error, Debug, miette::Diagnostic)]
pub enum WeftError {
    #[error("failed to read {path}")]
    #[diagnostic(code(weaft::io::read))]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to write {path}")]
    #[diagnostic(code(weaft::io::write))]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("could not find weaft.yaml at {0}")]
    #[diagnostic(
        code(weaft::project::missing_manifest),
        help("run `weaft init <name>` to scaffold a new project, or pass --manifest-path")
    )]
    MissingManifest(PathBuf),

    #[error("invalid weaft.yaml")]
    #[diagnostic(code(weaft::project::manifest))]
    Manifest {
        #[source_code]
        src: String,
        #[label("{label}")]
        span: SourceSpan,
        label: String,
    },

    #[error("template_imports[{entry}]: {message}")]
    #[diagnostic(code(weaft::project::template_imports))]
    TemplateImport { entry: usize, message: String },

    #[error("shared_resources entry `{from}`: {message}")]
    #[diagnostic(code(weaft::shared_resources))]
    SharedResource { from: String, message: String },

    #[error("invalid frontmatter in {path}")]
    #[diagnostic(code(weaft::parse::frontmatter))]
    Frontmatter {
        path: PathBuf,
        #[source_code]
        src: String,
        #[label("{label}")]
        span: SourceSpan,
        label: String,
    },

    #[error("{path} is missing its `+++`/`---` frontmatter block")]
    #[diagnostic(
        code(weaft::parse::no_frontmatter),
        help("skill and agent files must start with a YAML frontmatter block delimited by `---`")
    )]
    NoFrontmatter { path: PathBuf },

    #[error("template render failed for {host}: {artifact}")]
    #[diagnostic(code(weaft::compile::render))]
    Render {
        host: &'static str,
        artifact: String,
        #[source]
        source: Box<minijinja::Error>,
    },

    #[error("{host} subagent `{artifact}`: {reason}")]
    #[diagnostic(code(weaft::target::subagent))]
    SubagentRestriction {
        host: &'static str,
        artifact: String,
        reason: String,
    },

    /// A subagent restriction at one authored position, kept typed so lint can match its leaf.
    #[error("{host} subagent `{artifact}`: {reason}")]
    #[diagnostic(code(weaft::target::subagent))]
    AgentOverride {
        host: &'static str,
        artifact: String,
        path: FieldPath,
        reason: String,
    },

    #[error("unknown target: {id}")]
    #[diagnostic(code(weaft::target::unknown), help("{help}"))]
    UnknownTarget {
        /// The unrecognized target id the caller passed.
        id: String,
        /// The "known targets: ..." help, built from [`weaft_hosts::capability::known_ids`] at
        /// construction time so the list follows the registry (C-REGISTRY) rather than a frozen
        /// literal that silently omits later hosts like `antigravity`. miette interpolates it via
        /// the `help("{help}")` attribute.
        help: String,
    },

    #[error("unknown target: {id} ({kind} `{name}`)")]
    #[diagnostic(code(weaft::target::unknown), help("{help}"))]
    UnknownArtifactTarget {
        id: String,
        kind: &'static str,
        name: String,
        help: String,
    },

    #[error("capability matrix error: {host} folds {from} into {into}, which is not a native kind")]
    #[diagnostic(
        code(weaft::capability::fold_chain),
        help("a fold target must resolve Native within one hop (C-SUPPORT-DISPOSITION)")
    )]
    FoldChainTooDeep {
        host: &'static str,
        from: &'static str,
        into: &'static str,
    },

    #[error("invalid --param `{raw}`")]
    #[diagnostic(code(weaft::param::invalid), help("expected key=value"))]
    BadParam { raw: String },

    #[error("parameter `{name}` expects a {expected} value, got `{got}`")]
    #[diagnostic(code(weaft::param::type_mismatch))]
    ParamType {
        name: String,
        expected: &'static str,
        got: String,
    },

    #[error("invalid plugins_dir `{value}`: {reason}")]
    #[diagnostic(code(weaft::plugin::plugins_dir))]
    PluginsDir { value: String, reason: &'static str },

    #[error("invalid plugin name `{name}`: {reason}")]
    #[diagnostic(code(weaft::plugin::name))]
    PluginName { name: String, reason: &'static str },

    #[error("unknown plugin `{name}`")]
    #[diagnostic(code(weaft::plugin::unknown), help("known plugins: {known}"))]
    UnknownPlugin { name: String, known: String },

    #[error("invalid plugin.yaml for plugin `{plugin}`")]
    #[diagnostic(code(weaft::plugin::manifest))]
    PluginManifest {
        plugin: String,
        #[source_code]
        src: String,
        #[label("{label}")]
        span: SourceSpan,
        label: String,
    },

    #[error("`{folder}/` at the project root is not allowed when `plugins_dir:` is set")]
    #[diagnostic(
        code(weaft::plugin::root_sources),
        help("move sources into a plugin directory under `plugins_dir`")
    )]
    RootSources { folder: String },

    #[error("invalid `marketplace:` in weaft.yaml: {message}")]
    #[diagnostic(code(weaft::plugin::marketplace))]
    Marketplace { message: String },

    #[error("plugin `{plugin}`: {message}")]
    #[diagnostic(code(weaft::plugin::config))]
    PluginConfig { plugin: String, message: String },

    #[error(transparent)]
    #[diagnostic(transparent)]
    HookSource(#[from] crate::hooks::HookSourceError),
}

impl WeftError {
    /// Build an [`WeftError::UnknownTarget`] whose help lists every registered host id.
    #[must_use]
    pub fn unknown_target(id: impl Into<String>) -> Self {
        WeftError::UnknownTarget {
            id: id.into(),
            help: known_targets_help(),
        }
    }

    /// Like [`Self::unknown_target`], for an id declared in an artifact's own `targets.supported`.
    #[must_use]
    pub fn unknown_artifact_target(id: impl Into<String>, artifact: &Artifact) -> Self {
        WeftError::UnknownArtifactTarget {
            id: id.into(),
            kind: artifact.kind.serde_name(),
            name: artifact.frontmatter.name.clone(),
            help: known_targets_help(),
        }
    }
}

/// Derived from the registry so the list can't drift from the matrix (C-REGISTRY).
fn known_targets_help() -> String {
    format!(
        "known targets: {}",
        weaft_hosts::capability::known_ids().join(", ")
    )
}

/// Severity of a collected lint finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Error,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
}

/// An authored frontmatter position as typed components, such as `targets.codex.when.fast.model`.
///
/// Two paths are equal only when their components are; a literal key that contains a dot displays
/// quoted (`targets.codex."when.fast.model"`), so it never reads as the nested position.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldPath(Vec<String>);

impl FieldPath {
    /// A top-level frontmatter key.
    #[must_use]
    pub fn top_level(key: &str) -> Self {
        Self(vec![key.to_owned()])
    }

    /// The whole `targets.<host>` block.
    #[must_use]
    pub fn block(host: &str) -> Self {
        Self(vec!["targets".to_owned(), host.to_owned()])
    }

    /// The `targets.<host>.when` container.
    #[must_use]
    pub fn when_container(host: &str) -> Self {
        Self::override_leaf(host, None, "when")
    }

    /// The `targets.<host>.when.<param>` branch.
    #[must_use]
    pub fn when_branch(host: &str, param: &str) -> Self {
        let mut path = Self::when_container(host);
        path.0.push(param.to_owned());
        path
    }

    /// A direct `targets.<host>.<key>` leaf, or `targets.<host>.when.<param>.<key>` under `param`.
    #[must_use]
    pub fn override_leaf(host: &str, param: Option<&str>, key: &str) -> Self {
        let mut path =
            param.map_or_else(|| Self::block(host), |param| Self::when_branch(host, param));
        path.0.push(key.to_owned());
        path
    }
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, segment) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(".")?;
            }
            if segment.is_empty() || segment.contains(['.', '"', '`']) {
                write!(f, "{segment:?}")?;
            } else {
                f.write_str(segment)?;
            }
        }
        Ok(())
    }
}

/// How a finding relates to the authored leaf it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeafRole {
    /// A per-key advisory that a guard error for the same leaf replaces.
    Advisory,
    /// An error that withholds the artifact because of this leaf.
    Guard,
}

/// Compiler rules whose artifact findings name the project source they came from.
const SOURCED_RULES: &[&Rule] = &[
    &weaft_hosts::rules::WLC003,
    &weaft_hosts::rules::WLC004,
    &weaft_hosts::rules::WLC005,
    &weaft_hosts::rules::WLC016,
    &weaft_hosts::rules::WLC017,
    &weaft_hosts::rules::WLC018,
    &weaft_hosts::rules::WLS001,
    &weaft_hosts::rules::WLS015,
];

/// The kind and canonical name of the artifact a finding concerns.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ArtifactRef {
    pub kind: ArtifactKind,
    pub name: String,
}

#[derive(PartialEq, Eq, Hash)]
pub(crate) struct LeafIdentity<'a> {
    source: &'a str,
    artifact: &'a ArtifactRef,
    host: &'a str,
    plugin: Option<&'a str>,
    path: &'a FieldPath,
}

/// A single lint finding. Collected into a `Vec` and reported together.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    rule: &'static Rule,
    field: Option<(Option<&'static str>, String)>,
    leaf: Option<(FieldPath, LeafRole)>,
    pub severity: Severity,
    pub message: String,
    pub help: Option<String>,
    pub artifact: Option<ArtifactRef>,
    pub host: Option<String>,
    /// File path for a finding whose displayed context is a location.
    pub location: Option<String>,
    /// The project source the finding concerns, even when its displayed context omits it.
    source: Option<String>,
    /// The plugin whose unit raised the finding; `None` for flat and project-level findings.
    pub plugin: Option<String>,
}

impl Diagnostic {
    pub fn error(rule: &'static Rule, message: impl Into<String>) -> Self {
        Self::new(rule, Severity::Error, message.into())
    }

    pub fn warning(rule: &'static Rule, message: impl Into<String>) -> Self {
        Self::new(rule, Severity::Warning, message.into())
    }

    /// Only live rules owned by weaft may be emitted by this compiler.
    fn new(rule: &'static Rule, severity: Severity, message: String) -> Self {
        debug_assert!(rule.owner() == Owner::Weaft && rule.is_live());
        Self::from_rule(rule, severity, message)
    }

    /// Present an eligible native-linter diagnostic in compiler lint.
    pub fn embedded_warning(rule: &'static Rule, message: String) -> Self {
        debug_assert!(
            rule.owner() == Owner::WeaftLint && rule.is_live() && rule.runs_in_compiler()
        );
        Self::from_rule(rule, Severity::Warning, message)
    }

    fn from_rule(rule: &'static Rule, severity: Severity, message: String) -> Self {
        Self {
            rule,
            field: None,
            leaf: None,
            severity,
            message,
            help: None,
            artifact: None,
            host: None,
            location: None,
            source: None,
            plugin: None,
        }
    }

    #[must_use]
    pub(crate) fn with_field(mut self, host: Option<&'static str>, key: &str) -> Self {
        self.field = Some((host, key.to_owned()));
        self
    }

    /// Mark a per-key advisory for an authored leaf.
    #[must_use]
    pub fn with_leaf(mut self, path: FieldPath) -> Self {
        self.leaf = Some((path, LeafRole::Advisory));
        self
    }

    /// Mark an error that withholds the artifact because of an authored leaf.
    #[must_use]
    pub fn guarding(mut self, path: FieldPath) -> Self {
        self.leaf = Some((path, LeafRole::Guard));
        self
    }

    /// Whether this is an error-level guard that names `advisory`'s leaf for the same source
    /// file, artifact, host and plugin (ADR-0032 D6).
    pub fn replaces(&self, advisory: &Diagnostic) -> bool {
        self.guard_identity()
            .is_some_and(|guard| Some(guard) == advisory.advisory_identity())
    }

    pub(crate) fn guard_identity(&self) -> Option<LeafIdentity<'_>> {
        let (path, LeafRole::Guard) = self.leaf.as_ref()? else {
            return None;
        };
        if !self.is_error() {
            return None;
        }
        self.leaf_identity(path, self.host.as_deref()?)
    }

    pub(crate) fn advisory_identity(&self) -> Option<LeafIdentity<'_>> {
        let (path, LeafRole::Advisory) = self.leaf.as_ref()? else {
            return None;
        };
        // Top-level core advisories name their host only through the field.
        let host = self
            .host
            .as_deref()
            .or_else(|| self.field.as_ref().and_then(|(host, _)| *host))?;
        self.leaf_identity(path, host)
    }

    fn leaf_identity<'a>(&'a self, path: &'a FieldPath, host: &'a str) -> Option<LeafIdentity<'a>> {
        Some(LeafIdentity {
            source: self.source.as_deref()?,
            artifact: self.artifact.as_ref()?,
            host,
            plugin: self.plugin.as_deref(),
            path,
        })
    }

    pub fn field_covers(&self, host: Option<&str>, key: &str) -> bool {
        self.field
            .as_ref()
            .is_some_and(|(target, field)| field == key && (target.is_none() || *target == host))
    }

    pub fn rule(&self) -> &'static Rule {
        self.rule
    }

    #[must_use]
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    #[must_use]
    pub fn with_artifact(mut self, kind: ArtifactKind, name: impl Into<String>) -> Self {
        debug_assert!(self.location.is_none());
        self.artifact = Some(ArtifactRef {
            kind,
            name: name.into(),
        });
        self
    }

    #[must_use]
    pub fn with_host(mut self, host: impl Into<String>) -> Self {
        self.host = Some(host.into());
        self
    }

    /// Tag the finding with its plugin; `None` leaves it untagged.
    #[must_use]
    pub fn with_plugin(mut self, plugin: Option<&str>) -> Self {
        self.plugin = plugin.map(str::to_owned);
        self
    }

    #[must_use]
    pub fn with_location(mut self, location: impl Into<String>) -> Self {
        debug_assert!(self.artifact.is_none());
        self.location = Some(location.into());
        self
    }

    /// Preserve source attribution for display and artifact allowances.
    #[must_use]
    pub fn with_source_location(mut self, location: impl Into<String>) -> Self {
        debug_assert!(self.rule.owner() == Owner::WeaftLint || SOURCED_RULES.contains(&self.rule));
        self.location = Some(location.into());
        self
    }

    /// Attach a source file relative to the project root when possible.
    #[must_use]
    pub fn with_project_source(mut self, source: &Path, root: &Path) -> Self {
        let source = project_relative(source, root);
        self.source = Some(source.clone());
        self.with_source_location(source)
    }

    /// Record the project source for guard matching without showing it in the context.
    #[must_use]
    pub fn with_source_identity(mut self, source: &Path, root: &Path) -> Self {
        self.source = Some(project_relative(source, root));
        self
    }

    /// The parenthesized context appended to the diagnostic message.
    pub fn display_context(&self) -> String {
        match (&self.artifact, &self.host, &self.location) {
            (Some(artifact), Some(host), Some(location)) => {
                format!(" ({} → {host}, {location})", artifact.name)
            },
            (Some(artifact), None, Some(location)) => format!(" ({}, {location})", artifact.name),
            (None, Some(host), Some(location))
                if self.rule.owner() == Owner::WeaftLint
                    || self.rule == &weaft_hosts::rules::WLT001 =>
            {
                format!(" ({location} → {host})")
            },
            (Some(artifact), Some(host), _) => format!(" ({} → {host})", artifact.name),
            (Some(artifact), None, _) => format!(" ({})", artifact.name),
            (None, _, Some(location)) => format!(" ({location})"),
            (None, _, None) => String::new(),
        }
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// `source` relative to `root` when possible, as diagnostics display it.
pub(crate) fn project_relative(source: &Path, root: &Path) -> String {
    let source = source.strip_prefix(root).unwrap_or(source);
    match source.to_str() {
        Some(path) if !path.starts_with('"') => path.to_owned(),
        // Reserve the quoted form so a literal UTF-8 path cannot match it.
        _ => format!("{:?}", source.as_os_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::Diagnostic;
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules::{WLB001, WLB003, WLC001};

    #[test]
    fn displays_artifact_name() {
        let diagnostic = Diagnostic::warning(&WLC001, "dropped")
            .with_artifact(ArtifactKind::Settings, "settings");

        assert_eq!(diagnostic.display_context(), " (settings)");
        assert!(diagnostic.artifact.as_ref().is_some_and(|artifact| {
            artifact.kind == ArtifactKind::Settings && artifact.name == "settings"
        }));
    }

    #[test]
    fn displays_artifact_name_and_host() {
        let diagnostic = Diagnostic::warning(&WLB001, "over budget")
            .with_artifact(ArtifactKind::Skill, "review")
            .with_host("claude-code");

        assert_eq!(diagnostic.display_context(), " (review → claude-code)");
        assert_eq!(diagnostic.host.as_deref(), Some("claude-code"));
    }

    #[test]
    fn displays_emitted_location_without_artifact() {
        let diagnostic = Diagnostic::error(&WLB003, "over byte limit").with_location("AGENTS.md");

        assert_eq!(diagnostic.display_context(), " (AGENTS.md)");
        assert!(diagnostic.artifact.is_none());
        assert_eq!(diagnostic.location.as_deref(), Some("AGENTS.md"));
    }
}
