//! Target backends: thin shells that name a host and carry its capability matrix.
//!
//! Since the v2 migration the per-host facts — file layout, frontmatter key
//! casing, drop/fold disposition, serialization format — live in the capability matrix
//! ([`weaft_hosts::capability`]) and the pure pipeline stages, not in the backends. A
//! backend now declares only its [`Target::id`] and [`Target::capabilities`]; the generic
//! [`Target::emit_artifact`] default turns a resolved cell + framed body into an
//! [`EmittedFile`] via the matrix layout. Two seams stay open for the rare host that needs
//! them (ADR-0002): [`Target::field_transforms`] (codex's TOML body field) and
//! [`Target::post_emit`].
//!
//! Emitted file paths are relative to `dist/<target-id>/`. When two emitted files share a
//! relative path (e.g. every skill maps to a single `AGENTS.md`), the build layer
//! concatenates them — see [`EmittedFile::concatenate`].

pub mod agents_md;
pub mod antigravity;
pub mod claude_code;
pub mod codex;
pub mod cursor;
pub mod hooks;
pub mod opencode;
pub mod opencode_plugin;
pub mod package;
pub mod pi;
pub mod portable_hooks;
pub mod serialize;

pub use package::{InlineArtifact, PluginPackage};

use weaft_core::diag::{Diagnostic, FieldPath, WeftError};
use weaft_core::ir::Artifact;
use weaft_core::overrides::OverrideView;
use weaft_core::pipeline::emit::emit;
use weaft_core::pipeline::map::{FieldTransformSet, MappedFields, NoTransforms};
use weaft_core::pipeline::resolve::Resolved;
use weaft_core::plugin::Marketplace;
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::sourcemap::SourceEntry;

/// A file produced by a target backend.
#[derive(Debug, Clone)]
pub struct EmittedFile {
    /// Path relative to `dist/<target-id>/`.
    pub relative_path: std::path::PathBuf,
    pub contents: Vec<u8>,
    /// If true, contents from multiple artifacts sharing this path are concatenated
    /// (used for the single-file `AGENTS.md` target). Binary/unique files set false.
    pub concatenate: bool,
    /// The plugin that owns this file in a collection; `None` for flat and project-level files.
    pub plugin: Option<String>,
}

impl EmittedFile {
    pub fn text(path: impl Into<std::path::PathBuf>, contents: String) -> Self {
        Self {
            relative_path: path.into(),
            contents: contents.into_bytes(),
            concatenate: false,
            plugin: None,
        }
    }

    pub fn section(path: impl Into<std::path::PathBuf>, contents: String) -> Self {
        Self {
            relative_path: path.into(),
            contents: contents.into_bytes(),
            concatenate: true,
            plugin: None,
        }
    }
}

/// An emitted file and the source that must follow it through post-processing.
#[derive(Debug)]
pub struct ArtifactEmission {
    pub file: EmittedFile,
    pub source: SourceEntry,
}

/// The shared no-op transform set returned by [`Target::field_transforms`]'s default. Most
/// hosts need no value surgery, so they all borrow this one static (ADR-0002 point 1).
static NO_TRANSFORMS: NoTransforms = NoTransforms;

/// A compilation target / host backend.
///
/// A backend is intentionally thin: it names the host and exposes the host's capability
/// matrix. Everything format-specific — layout, frontmatter keys, disposition — is driven
/// by the matrix and the pure pipeline stages (resolve → map → serialize → emit).
/// Backends can validate authored values and adapt host-specific framing.
pub trait Target {
    fn id(&self) -> &'static str;
    fn capabilities(&self) -> &'static HostCapabilities;

    /// Reject declarations the selected host cannot represent before rendering. `view` is the
    /// artifact's validated, selected `targets.<host>` block with its authored leaves.
    fn validate_artifact(
        &self,
        _artifact: &Artifact,
        _view: &OverrideView,
    ) -> Result<(), WeftError> {
        Ok(())
    }

    /// Compile-owned errors that withhold `artifact` on this host, collected for every selected
    /// artifact before any render (ADR-0029, ADR-0035). The caller adds the plugin and source.
    fn preflight(&self, _artifact: &Artifact, _view: &OverrideView) -> Vec<Diagnostic> {
        Vec::new()
    }

    /// The host's field-value transform set (ADR-0002's first seam). The default is a shared
    /// no-op: a field flagged `transform: true` in the matrix flows through the generic map
    /// unchanged unless the backend adapts its value.
    fn field_transforms(&self) -> &'static dyn FieldTransformSet {
        &NO_TRANSFORMS
    }

    /// Frame mapped fields and a rendered body for the host's reader.
    fn frame_artifact(&self, resolved: &Resolved<'_>, fields: MappedFields, body: &str) -> String {
        let format = if resolved.is_reference_file() {
            weaft_hosts::serfmt::SerFormat::PlainMarkdown
        } else {
            resolved.cell.format
        };
        serialize::frame(format, &fields, body)
    }

    /// Emit one resolved artifact into an [`EmittedFile`] from its already-framed body.
    ///
    /// The default delegates to the pure [`emit`] stage — the relative path comes purely
    /// from the resolved cell's layout template (`{name}` substituted), and the `merge` flag
    /// becomes [`EmittedFile::concatenate`]. The framed body is carried through unchanged. A
    /// host whose framing needs a final adjustment (agents-md trims its `PlainMarkdown`
    /// sections) overrides this.
    fn emit_artifact(&self, resolved: &Resolved<'_>, name: &str, framed: String) -> EmittedFile {
        let spec = emit(resolved, name, framed);
        EmittedFile {
            relative_path: spec.relative_path,
            contents: spec.contents.into_bytes(),
            concatenate: spec.merge,
            plugin: spec.plugin,
        }
    }

    /// A post-emission hook over all of this host's files (ADR-0002's second seam). The
    /// default is a no-op; a host that needs to rewrite or inject files after the per-artifact
    /// emit (none today) overrides it.
    fn post_emit(&self, _files: &mut Vec<ArtifactEmission>) {}

    /// Emit host-specific plugin package manifests and marketplace index files (ADR-0013).
    /// Use the selected host view that resolved the package contents. The default emits nothing.
    fn package_files(
        &self,
        _host: &HostCapabilities,
        _packages: &[PluginPackage<'_>],
        _marketplace: Option<&Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        Ok(vec![])
    }
}

/// Top-level keys that configure a subagent's callable tool boundary.
const RESTRICTION_KEYS: &[&str] = &[
    "allowedTools",
    "allowed_tools",
    "allowed-tools",
    "disabledTools",
    "disallowedTools",
    "disallowed_tools",
    "disallowed-tools",
    "inheritMcp",
    "inheritCustomizations",
    "mcpServers",
    "mcp_servers",
    "mcpDirectTools",
    "excludeTools",
    "allowNestedSubagents",
    "allowedAgents",
    "maxSubagentDepth",
    "permission",
    "permissions",
    "toolBudget",
    "mutationTools",
    "disabled",
    "commandExecutionPolicy",
    "extensions",
    "subagentOnlyExtensions",
];

/// One authored subagent position a host cannot represent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rejection {
    pub(crate) path: FieldPath,
    pub(crate) reason: String,
}

/// Every top-level restriction key and every `targets.<host>` leaf outside `admitted`, direct or
/// conditional, active or not, in authored order. `view` must be the artifact's view for `host`;
/// a raw key the view does not account for stays rejected, so an unselected block stays closed.
pub(crate) fn agent_rejections(
    host: &str,
    artifact: &Artifact,
    view: &OverrideView,
    admitted: &[&str],
) -> Vec<Rejection> {
    let rejection = |path: FieldPath, what: &str| {
        let reason = format!("cannot represent the authored `{path}` {what}");
        Rejection { path, reason }
    };
    let mut out: Vec<Rejection> = RESTRICTION_KEYS
        .iter()
        .filter(|key| artifact.frontmatter.fields.contains_key(**key))
        .map(|key| rejection(FieldPath::top_level(key), "restriction"))
        .collect();
    let Some(block) = artifact.frontmatter.targets.override_for(host) else {
        return out;
    };
    let Some(mapping) = block.as_mapping() else {
        out.push(rejection(FieldPath::block(host), "block"));
        return out;
    };
    if !admitted.is_empty() {
        out.extend(metadata_rejections(host, mapping, view, admitted));
        return out;
    }
    if mapping.is_empty() {
        return out;
    }
    for key in mapping.keys() {
        match key.as_str() {
            Some("when") => {},
            Some(key)
                if view
                    .leaves()
                    .iter()
                    .any(|leaf| leaf.param.is_none() && leaf.key == key) => {},
            Some(key) => out.push(rejection(
                FieldPath::override_leaf(host, None, key),
                "subagent override",
            )),
            None => out.push(rejection(FieldPath::block(host), "block key")),
        }
    }
    out.extend(
        view.leaves()
            .iter()
            .map(|leaf| rejection(leaf.field_path(), "subagent override")),
    );
    // A host that admits nothing keeps even an empty `when` mapping closed.
    if out.is_empty() && mapping.contains_key("when") {
        out.push(rejection(
            FieldPath::when_container(host),
            "subagent override",
        ));
    }
    out
}

/// Reconcile raw positions against the view, including branches that have no effective writes.
fn metadata_rejections(
    host: &str,
    mapping: &yaml_serde::Mapping,
    view: &OverrideView,
    admitted: &[&str],
) -> Vec<Rejection> {
    let mut out = Vec::new();
    let mut reported = std::collections::BTreeSet::new();
    let mut reject = |path: FieldPath, what: &str| {
        if reported.insert(path.clone()) {
            let reason = format!("cannot represent the authored `{path}` {what}");
            out.push(Rejection { path, reason });
        }
    };
    let matches = |path: &FieldPath, key: &str, value: &yaml_serde::Value| {
        admitted.contains(&key)
            && view
                .leaves()
                .iter()
                .any(|leaf| leaf.host == host && leaf.field_path() == *path && leaf.value == *value)
    };
    for (key, value) in mapping {
        match key.as_str() {
            Some("when") => {
                let Some(branches) = value.as_mapping() else {
                    reject(FieldPath::when_container(host), "conditional container");
                    continue;
                };
                for (name, branch) in branches {
                    let Some(name) = name.as_str() else {
                        reject(FieldPath::when_container(host), "conditional container");
                        continue;
                    };
                    let Some(fields) = branch.as_mapping() else {
                        reject(FieldPath::when_branch(host, name), "conditional branch");
                        continue;
                    };
                    for (key, value) in fields {
                        let Some(key) = key.as_str() else {
                            reject(FieldPath::when_branch(host, name), "conditional branch");
                            continue;
                        };
                        let path = FieldPath::override_leaf(host, Some(name), key);
                        if key == "when" || !matches(&path, key, value) {
                            reject(path, "subagent override");
                        }
                    }
                }
            },
            Some(key) => {
                let path = FieldPath::override_leaf(host, None, key);
                if !matches(&path, key, value) {
                    reject(path, "subagent override");
                }
            },
            None => reject(FieldPath::block(host), "block key"),
        }
    }
    out
}

/// Reject the first unsupported configuration that can alter an agent's callable tool boundary,
/// keeping its authored position typed.
fn reject_agent_overrides(
    host: &'static str,
    artifact: &Artifact,
    view: &OverrideView,
    admitted: &[&str],
) -> Result<(), WeftError> {
    match agent_rejections(host, artifact, view, admitted)
        .into_iter()
        .next()
    {
        Some(Rejection { path, reason }) => Err(WeftError::AgentOverride {
            host,
            artifact: artifact.frontmatter.name.clone(),
            path,
            reason,
        }),
        None => Ok(()),
    }
}

static CLAUDE_CODE: claude_code::ClaudeCode = claude_code::ClaudeCode;
static CURSOR: cursor::Cursor = cursor::Cursor;
static AGENTS_MD: agents_md::AgentsMd = agents_md::AgentsMd;
static OPENCODE: opencode::Opencode = opencode::Opencode;
static CODEX: codex::Codex = codex::Codex;
static ANTIGRAVITY: antigravity::Antigravity = antigravity::Antigravity;
static PI: pi::Pi = pi::Pi::new(false);
static PI_SUBAGENTS: pi::Pi = pi::Pi::new(true);

/// Resolve a target backend by its id.
pub fn target_by_id(id: &str) -> Option<&'static dyn Target> {
    match id {
        "claude-code" => Some(&CLAUDE_CODE),
        "cursor" => Some(&CURSOR),
        "agents-md" => Some(&AGENTS_MD),
        "opencode" => Some(&OPENCODE),
        "codex" => Some(&CODEX),
        "antigravity" => Some(&ANTIGRAVITY),
        "pi" => Some(&PI),
        _ => None,
    }
}

/// Resolve the backend for the project's effective capability view.
pub fn target_for_host(host: &HostCapabilities) -> Option<&'static dyn Target> {
    if host.id == capability::PI.id && host.supports_subagents {
        return Some(&PI_SUBAGENTS);
    }
    target_by_id(host.id)
}

/// All target backends, in display order — the same order as [`weaft_hosts::capability::all`]
/// (ADR-0003 parallel slices, joined by id).
pub fn all_targets() -> Vec<&'static dyn Target> {
    vec![
        &CLAUDE_CODE,
        &CURSOR,
        &AGENTS_MD,
        &OPENCODE,
        &CODEX,
        &ANTIGRAVITY,
        &PI,
    ]
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
