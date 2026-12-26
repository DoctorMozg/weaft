//! Guard-loss classification for `WLC019 guard-not-enforced` (ADR-0049).
//!
//! Pure classifier over one resolved artifact projection: uses the same effective override and
//! top-level fallback policy as [`crate::pipeline::map`], plus documented host/scope rules.

mod skill;
mod subagent;

use crate::diag::Diagnostic;
use crate::ir::Artifact;
use crate::pipeline::denylist::{self, FallbackRead};
use crate::pipeline::overrides::{AuthoredLeaf, ClaudeActivationCandidates, OverrideView};
use crate::pipeline::resolve::{Placement, Resolved};
use std::path::Path;
use weaft_hosts::capability::{CLAUDE_CODE, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC019;
use yaml_serde::Value;

pub(super) const REMEDY_EXCLUDE: &str =
    "supply a supported host mapping or exclude this artifact from the target";
pub(super) const REMEDY_INVALID: &str =
    "fix the invalid guard value or remove the conflicting alias";
pub(super) const REMEDY_CLAUDE_PROJECT: &str =
    "move this subagent to project scope or drop the guard for plugin packages";

/// Inputs to the pure guard-loss classifier for one admitted `(artifact, host)` projection.
pub struct GuardCheckInput<'a> {
    pub resolved: &'a Resolved<'a>,
    pub host: &'a HostCapabilities,
    pub artifact: &'a Artifact,
    pub view: &'a OverrideView,
    pub claude_activation: &'a ClaudeActivationCandidates,
    pub root: &'a Path,
}

/// Classify every authored activation or tool guard that `input.host` cannot enforce or that has
/// an invalid value on this projection, returning `WLC019` warnings.
#[must_use]
pub fn check_guards(input: &GuardCheckInput<'_>) -> Vec<Diagnostic> {
    if !input.resolved.renders() {
        return Vec::new();
    }
    let mut checker = GuardChecker {
        input,
        out: Vec::new(),
    };
    match input.artifact.kind {
        ArtifactKind::Skill => skill::check_skill_guards(&mut checker),
        ArtifactKind::Subagent => subagent::check_subagent_guards(&mut checker),
        _ => {},
    }
    checker.out
}

pub(super) struct GuardChecker<'a> {
    pub(super) input: &'a GuardCheckInput<'a>,
    out: Vec<Diagnostic>,
}

/// Selected value of a Claude-or-top-level guard for this projection.
pub(super) enum GuardSource<'a> {
    Absent,
    Invalid { path: String, reason: &'static str },
    Value { path: String, value: &'a Value },
}

impl<'a> GuardChecker<'a> {
    pub(super) fn push(&mut self, message: String, help: &'static str) {
        self.out.push(
            Diagnostic::warning(&WLC019, message)
                .with_artifact(
                    self.input.artifact.kind,
                    &self.input.artifact.frontmatter.name,
                )
                .with_host(self.input.resolved.host_id)
                .with_plugin(self.input.resolved.plugin)
                .with_project_source(&self.input.artifact.source_path, self.input.root)
                .with_help(help),
        );
    }

    pub(super) fn is_claude_native(&self, kind: ArtifactKind) -> bool {
        self.input.host.id == CLAUDE_CODE.id
            && self.input.resolved.effective_kind == kind
            && !self.input.resolved.layout.merge
            && !self.input.resolved.is_reference_file()
    }

    pub(super) fn host_id(&self) -> &'static str {
        self.input.resolved.host_id
    }

    pub(super) fn is_claude(&self) -> bool {
        self.input.host.id == CLAUDE_CODE.id
    }

    pub(super) fn unread_claude_alias(
        &self,
        canonical: &str,
        alias: &str,
    ) -> Option<&'a AuthoredLeaf> {
        if !self.is_claude() || self.input.view.get(canonical).is_some() {
            return None;
        }
        active_override_leaf(self.input.view, alias).filter(|leaf| !leaf.value.is_null())
    }

    pub(super) fn select_claude_or_top(
        &self,
        kind: ArtifactKind,
        canonical: &str,
    ) -> GuardSource<'a> {
        if self.is_claude() {
            if let Some(value) = self.input.view.get(canonical) {
                if value.is_null() {
                    return GuardSource::Absent;
                }
                let path = self
                    .input
                    .view
                    .leaf(canonical)
                    .map_or_else(|| canonical.to_owned(), |leaf| leaf.path.clone());
                return GuardSource::Value { path, value };
            }
        }
        match denylist::read_top_level_fallback(
            self.input.artifact,
            CLAUDE_CODE.id,
            kind,
            canonical,
        ) {
            FallbackRead::Absent => GuardSource::Absent,
            FallbackRead::Conflict { first_key } => GuardSource::Invalid {
                path: first_key.to_owned(),
                reason: "invalid conflicting alias values in the same block",
            },
            FallbackRead::Single { key, value } => {
                if value.is_null() {
                    GuardSource::Absent
                } else {
                    GuardSource::Value {
                        path: key.to_owned(),
                        value,
                    }
                }
            },
        }
    }

    pub(super) fn check_string_list_guard(
        &mut self,
        kind: ArtifactKind,
        canonical: &str,
        unread_alias: Option<&str>,
        enforced: bool,
    ) -> Vec<String> {
        if let Some(alias) = unread_alias {
            if let Some(leaf) = self.unread_claude_alias(canonical, alias) {
                self.report_unread_string_list(leaf);
            }
        }
        match self.select_claude_or_top(kind, canonical) {
            GuardSource::Absent => Vec::new(),
            GuardSource::Invalid { path, reason } => {
                self.push(format!("`{path}`: {reason}"), REMEDY_INVALID);
                Vec::new()
            },
            GuardSource::Value { path, value } => match denylist::parse_string_list(value) {
                Err(()) => {
                    self.push(
                        format!(
                            "`{path}` has an invalid guard value: must be a string or list of nonempty strings"
                        ),
                        REMEDY_INVALID,
                    );
                    Vec::new()
                },
                Ok(items) => {
                    if !items.is_empty() && !enforced {
                        let host = self.host_id();
                        self.push(
                            format!("`{host}` cannot enforce the authored guard `{path}`"),
                            REMEDY_EXCLUDE,
                        );
                    }
                    items
                },
            },
        }
    }

    fn report_unread_string_list(&mut self, leaf: &AuthoredLeaf) {
        let path = &leaf.path;
        match denylist::parse_string_list(&leaf.value) {
            Err(()) => self.push(
                format!(
                    "`{path}` has an invalid guard value: must be a string or list of nonempty strings"
                ),
                REMEDY_INVALID,
            ),
            Ok(items) if !items.is_empty() => {
                let host = self.host_id();
                self.push(
                    format!("`{host}` does not read `{path}`, so the guard is not enforced"),
                    REMEDY_EXCLUDE,
                );
            },
            Ok(_) => {},
        }
    }

    pub(super) fn check_hooks_guard(
        &mut self,
        kind: ArtifactKind,
        enforced: bool,
        remedy: &'static str,
    ) {
        match self.select_claude_or_top(kind, "hooks") {
            GuardSource::Absent => {},
            GuardSource::Invalid { path, reason } => {
                self.push(format!("`{path}`: {reason}"), REMEDY_INVALID);
            },
            GuardSource::Value { path, value } => match value.as_mapping() {
                Some(map) if map.is_empty() => {},
                Some(_) => {
                    if !enforced {
                        let msg = if self.is_claude()
                            && self.input.resolved.placement == Placement::Package
                        {
                            format!("`claude-code` plugin subagents ignore scoped `{path}`")
                        } else {
                            format!(
                                "`{}` cannot enforce authored scoped `{path}`",
                                self.host_id()
                            )
                        };
                        self.push(msg, remedy);
                    }
                },
                None => self.push(
                    format!("`{path}` has an invalid hooks guard value: must be a mapping"),
                    REMEDY_INVALID,
                ),
            },
        }
    }
}

fn active_override_leaf<'a>(view: &'a OverrideView, key: &str) -> Option<&'a AuthoredLeaf> {
    let mut matching = view.leaves().iter().filter(|leaf| leaf.key == key);
    matching
        .clone()
        .find(|leaf| leaf.active && leaf.param.is_some())
        .or_else(|| matching.find(|leaf| leaf.param.is_none()))
}

#[cfg(test)]
mod tests;
