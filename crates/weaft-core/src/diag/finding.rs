use super::field_path::FieldPath;
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{Owner, Rule};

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
    &weaft_hosts::rules::WLC019,
    &weaft_hosts::rules::WLP006,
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
#[path = "finding_tests.rs"]
mod tests;
