//! Typed rule findings shared by lint passes and output formats.

use serde::Serialize;

use crate::hosts::rules::{Owner, Rule};

/// Severity after applying the rule default and run options.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    Warning,
    Error,
}

impl Severity {
    /// Severity label used in text output.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// A weaft project artifact that contributed to the emitted file.
#[derive(Clone, Serialize)]
pub struct Source {
    pub artifact: String,
    pub source_path: String,
}

/// One problem reported by a live linter rule.
pub struct Finding {
    rule: &'static Rule,
    pub severity: Severity,
    /// Root-relative file path with slash separators.
    pub path: String,
    /// File-relative, one-based line, if available.
    pub line: Option<usize>,
    /// One-based column, if exact.
    pub column: Option<usize>,
    pub message: String,
    /// Concrete frontmatter key, when used for compiler deduplication.
    pub field: Option<String>,
    pub help: Option<String>,
    /// An existing companion or script implicated by a finding at another file.
    pub related_path: Option<String>,
    pub(crate) missing_reference: Option<String>,
    /// Host whose behavior the finding describes, if applicable.
    pub host: Option<&'static str>,
    /// Whole-file provenance in the compiler's section order.
    pub sources: Vec<Source>,
}

impl Finding {
    /// Build a finding with the rule's selected severity and file path.
    pub fn new(
        rule: &'static Rule,
        severity: Severity,
        path: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        debug_assert!(
            rule.owner() == Owner::WeaftLint && rule.is_live(),
            "expected a live weaft-lint finding rule, got {rule}",
        );
        Self {
            rule,
            severity,
            path: path.into(),
            line: None,
            column: None,
            message: message.into(),
            field: None,
            help: None,
            related_path: None,
            missing_reference: None,
            host: None,
            sources: Vec::new(),
        }
    }

    /// Add the known source coordinates.
    #[must_use]
    pub const fn at(mut self, line: Option<usize>, column: Option<usize>) -> Self {
        self.line = line;
        self.column = column;
        self
    }

    #[must_use]
    pub(crate) fn with_field(mut self, key: &str) -> Self {
        self.field = Some(key.to_owned());
        self
    }

    /// Add guidance for fixing the finding.
    #[must_use]
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    #[must_use]
    pub(crate) fn with_related_path(mut self, path: &str) -> Self {
        self.related_path = Some(path.to_owned());
        self
    }

    /// Include the related file in existing text and JSON v1 help.
    pub fn explain_related(&mut self, authored: Option<&str>) {
        let Some(path) = &self.related_path else {
            return;
        };
        let location = match authored {
            Some(authored) => format!("related file: {path} (from {authored})"),
            None => format!("related file: {path}"),
        };
        if let Some(help) = self.help.as_mut() {
            help.push_str(". ");
            help.push_str(&location);
        } else {
            self.help = Some(location);
        }
    }

    /// Associate the finding with the relevant host.
    #[must_use]
    pub const fn for_host(mut self, host: &'static str) -> Self {
        self.host = Some(host);
        self
    }

    /// Attach the contributing artifacts of the emitted file.
    #[must_use]
    pub fn with_sources(mut self, sources: Vec<Source>) -> Self {
        self.sources = sources;
        self
    }

    /// Return the registered rule for this finding.
    pub const fn rule(&self) -> &'static Rule {
        self.rule
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::{Finding, Severity};
    use crate::hosts::rules::WLB001;

    #[test]
    #[should_panic(expected = "weaft-lint finding rule")]
    fn finding_rejects_a_weaft_owned_rule() {
        let _finding = Finding::new(&WLB001, Severity::Warning, "example.md", "warning");
    }
}
