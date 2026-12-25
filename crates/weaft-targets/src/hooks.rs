//! Hook translation (ADR-0027 D6, ADR-0028 D7): one parsed `hooks/hooks.json` to one host's
//! hook file, driven by the host's [`HookDialect`] data.
//!
//! Each handler resolves its explicit `targets.<host>` action first, then identity. There is no
//! implicit remap: a handler with no verified route is a host-local error.

mod adapt;
mod handler;
mod matcher;
mod output;
mod report;
mod translate;

#[cfg(test)]
mod test_support;

use crate::portable_hooks::RouteMode;
use std::fmt;
use std::path::{Path, PathBuf};
use weaft_core::hooks::{HookDocument, JsonValue};
use weaft_hosts::hooks::HookDialect;
use weaft_hosts::ordered_json::encode_json;

/// Who the translation is for: host id, owning plugin and the source file.
#[derive(Debug, Clone, Copy)]
pub struct HookContext<'a> {
    pub host: &'static str,
    pub plugin: Option<&'a str>,
    pub source_path: &'a Path,
}

/// A successful translation: the host file (if any handler survived), route notices and advisories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookTranslation {
    /// `None` when every handler was dropped or the document had no handlers.
    pub output: Option<TranslatedHooks>,
    pub notices: Vec<HookRouteNotice>,
    pub advisories: Vec<HookTranslationAdvisory>,
}

/// The ordered output document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslatedHooks {
    document: JsonValue,
    adapter_scripts: Vec<String>,
}

impl TranslatedHooks {
    #[must_use]
    pub fn needs_adapter(&self) -> bool {
        !self.adapter_scripts.is_empty()
    }

    #[must_use]
    pub fn adapter_scripts(&self) -> &[String] {
        &self.adapter_scripts
    }

    /// Deterministic JSON bytes via [`encode_json`]: 2-space indented, object members in output
    /// order, number literals verbatim, trailing newline.
    #[must_use]
    pub fn to_json(&self) -> String {
        encode_json(&self.document)
    }
}

/// One admitted route action, reported per ADR-0028 determination 5.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookRouteNotice {
    pub host: &'static str,
    pub plugin: Option<String>,
    pub source_path: PathBuf,
    /// Pointer of the routed handler.
    pub pointer: String,
    /// Authored source event.
    pub event: String,
    /// Authored source group matcher.
    pub matcher: Option<String>,
    pub outcome: RouteOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteOutcome {
    Moved {
        event: String,
    },
    Replaced {
        event: String,
        matcher: Option<String>,
    },
    Dropped,
    Adapted {
        event: String,
    },
}

/// A host-local translation failure for one handler, group, event or envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookTranslationError {
    pub host: &'static str,
    pub plugin: Option<String>,
    pub source_path: PathBuf,
    pub pointer: String,
    pub reason: String,
}

impl fmt::Display for HookTranslationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.host)?;
        if let Some(plugin) = &self.plugin {
            write!(f, " (plugin `{plugin}`)")?;
        }
        write!(f, ": {}", self.source_path.display())?;
        if !self.pointer.is_empty() {
            write!(f, " at {}", self.pointer)?;
        }
        write!(f, ": {}", self.reason)
    }
}

impl std::error::Error for HookTranslationError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookTranslationAdvisory {
    /// A cosmetic member the host has no field for was left out.
    OmittedCosmetic { pointer: String, key: String },
    /// Valid but empty result; no file is written.
    Empty,
}

/// Translate `doc` for one host. Every error is collected; any error fails the translation.
pub fn translate(
    doc: &HookDocument,
    dialect: &HookDialect,
    ctx: &HookContext<'_>,
) -> Result<HookTranslation, Vec<HookTranslationError>> {
    translate::run(doc, dialect, ctx, RouteMode::Package)
}

/// Translate for isolated replay only. Candidate commands require pinned evidence before publication.
pub fn translate_candidate(
    doc: &HookDocument,
    dialect: &HookDialect,
    ctx: &HookContext<'_>,
) -> Result<HookTranslation, Vec<HookTranslationError>> {
    translate::run(doc, dialect, ctx, RouteMode::Replay)
}
