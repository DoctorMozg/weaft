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

/// The opencode and codex backends + their registration.
///
/// These tests pin the `opencode` and `codex` [`Target`] impls and their entries in [`target_by_id`] / [`all_targets`]. They
/// drive the *real* pipeline through the backend a host id resolves to — `resolve` →
/// [`map_fields`] → [`Target::frame_artifact`] → [`Target::emit_artifact`] — so each one exercises the
/// backend's id, its `capabilities()` matrix cell, its `field_transforms()`, and the matrix-driven
/// emit path.
///
/// Both backends must be registered in the same order as [`weaft_hosts::capability::all`].
///
/// Note: the two codex hard-byte cli tests in `weaft-cli/tests/cli_tests.rs` cover the
/// `merge_and_check` byte path; these are disjoint backend-behavior tests (registration, TOML
/// framing of the codex subagent, and the opencode/codex layout paths).
#[cfg(test)]
mod new_backend_tests {
    use super::{all_targets, target_by_id};
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use weaft_core::ir::{Artifact, ArtifactMeta, Targets};
    use weaft_core::overrides::OverrideView;
    use weaft_core::pipeline::map::map_fields;
    use weaft_core::pipeline::resolve::{Scope, resolve};
    use weaft_hosts::capability;
    use weaft_hosts::kind::ArtifactKind;

    /// A bare file-backed artifact of `kind` named `name`, with no per-target overrides and an
    /// optional set of top-level fields (the `FieldSource::TopLevel` read site used by subagent
    /// field-maps). `resolve` only reads `artifact.kind`; `map_fields` reads `name`/`description`
    /// structurally and any top-level `fields`.
    fn artifact(kind: ArtifactKind, name: &str, body: &str) -> Artifact {
        Artifact {
            kind,
            frontmatter: ArtifactMeta {
                name: name.to_string(),
                description: format!("{name} description"),
                targets: Targets::default(),
                when: None,
                kind_override: None,
                fields: BTreeMap::new(),
            },
            body: body.to_string(),
            source_path: PathBuf::from(format!("{}/{name}.md", kind.as_str())),
        }
    }

    /// Drive one artifact through the real pipeline for the backend `id` resolves to, returning
    /// the produced [`EmittedFile`]. This is the honest end-to-end path; it panics at the
    /// `target_by_id(...).expect(...)` boundary if the backend is not registered.
    fn emit_through_backend(id: &str, art: &Artifact) -> super::EmittedFile {
        let backend = target_by_id(id)
            .unwrap_or_else(|| panic!("target_by_id({id:?}) must resolve to a backend"));
        let host = backend.capabilities();
        let resolved = resolve(art, host, Scope::Project);
        let mapped = map_fields(
            &resolved,
            art,
            &OverrideView::empty(),
            backend.field_transforms(),
        );
        let framed = backend.frame_artifact(&resolved, mapped, &art.body);
        backend.emit_artifact(&resolved, &art.frontmatter.name, framed)
    }

    #[test]
    fn target_by_id_resolves_opencode_backend() {
        // `target_by_id("opencode")` must return the opencode backend and the
        // backend must report its own id (the registry key and the backend id must agree).
        let backend =
            target_by_id("opencode").expect("target_by_id(\"opencode\") must resolve to a backend");
        assert_eq!(
            backend.id(),
            "opencode",
            "the opencode backend must report id == \"opencode\"",
        );
        // Its capability matrix must be the opencode host const (the registry key joins the two
        // parallel slices by id — ADR-0003).
        assert_eq!(
            backend.capabilities().id,
            "opencode",
            "the opencode backend must carry the opencode capability matrix",
        );
    }

    #[test]
    fn target_by_id_resolves_codex_backend() {
        // `target_by_id("codex")` must return the codex backend with id
        // "codex" and the codex capability matrix.
        let backend =
            target_by_id("codex").expect("target_by_id(\"codex\") must resolve to a backend");
        assert_eq!(
            backend.id(),
            "codex",
            "the codex backend must report id == \"codex\"",
        );
        assert_eq!(
            backend.capabilities().id,
            "codex",
            "the codex backend must carry the codex capability matrix",
        );
    }

    #[test]
    fn all_targets_matches_capability_all_order_including_new_backends() {
        // ADR-0003 parallel-slice ordering: the targets slice (`all_targets`) must list backends
        // in the SAME order as the core slice (`capability::all`); an exact id-sequence match keeps
        // the two slices in lockstep as hosts are appended to both.
        let target_ids: Vec<&'static str> = all_targets().iter().map(|t| t.id()).collect();
        let capability_ids: Vec<&'static str> = capability::all().iter().map(|h| h.id).collect();

        assert_eq!(
            target_ids, capability_ids,
            "all_targets() must list backend ids in the same order as capability::all() \
             (ADR-0003 parallel slices); opencode and codex are missing or mis-ordered",
        );
        // Pin the two new ids explicitly so a regression that drops one is unambiguous.
        assert!(
            target_ids.contains(&"opencode"),
            "all_targets() must include the opencode backend; got {target_ids:?}",
        );
        assert!(
            target_ids.contains(&"codex"),
            "all_targets() must include the codex backend; got {target_ids:?}",
        );
    }

    #[test]
    fn codex_subagent_emits_valid_toml_with_body_under_developer_instructions() {
        // The headline codex behavior: a Subagent resolves to the codex `.toml` cell
        // (SerFormat::Toml), and the rendered body is carried in the `developer_instructions`
        // field of a VALID TOML document — not appended as trailing prose. We parse the framed
        // output with the `toml` crate (already a targets dependency) to assert real TOML validity,
        // then assert the carrier field holds the body and the structural `name` is present.
        let body = "Review the diff carefully and flag any destructive operations.";
        let art = artifact(ArtifactKind::Subagent, "code-reviewer", body);

        let emitted = emit_through_backend("codex", &art);

        // The emitted file lands at the codex subagent path and is its own (non-merged) file.
        assert_eq!(
            emitted.relative_path,
            Path::new(".codex/agents/code-reviewer.toml"),
            "codex Subagent must emit a `.codex/agents/<name>.toml` document",
        );

        let text = String::from_utf8(emitted.contents.clone())
            .expect("codex subagent output must be valid UTF-8");

        // Real structural validity: the output must parse as a TOML document.
        let parsed: toml::Table = toml::from_str(&text).unwrap_or_else(|e| {
            panic!("codex subagent output must be valid TOML: {e}\n---\n{text}")
        });

        // The rendered body must be carried under `developer_instructions`.
        let dev_instructions = parsed
            .get("developer_instructions")
            .and_then(toml::Value::as_str)
            .expect("codex subagent TOML must carry the body under `developer_instructions`");
        assert!(
            dev_instructions.contains("Review the diff carefully"),
            "the rendered body must reach the developer_instructions field; got {dev_instructions:?}",
        );

        // The structural `name` field maps through (the codex subagent field-map declares it).
        assert_eq!(
            parsed.get("name").and_then(toml::Value::as_str),
            Some("code-reviewer"),
            "codex subagent TOML must carry the structural `name` field",
        );
    }

    #[test]
    fn reference_role_emits_package_markdown_and_keeps_project_toml() {
        use weaft_core::pipeline::resolve::Placement;

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart");
        let project = weaft_core::parse::load_project(&root).unwrap();
        let agent = project
            .artifacts
            .iter()
            .find(|a| a.kind == ArtifactKind::Subagent && a.frontmatter.name == "code-reviewer")
            .unwrap();
        let target = target_by_id("codex").unwrap();
        let host = target.capabilities();
        let declared = &project.info.parameters;
        let params = weaft_core::params::resolve(declared, &[]).unwrap();
        let view = weaft_core::overrides::select(agent, host.id, declared, &params).unwrap();
        let role_body = "A rendered role prompt.\n";
        let emit = |scope| {
            let resolved = resolve(agent, host, scope);
            let mapped = map_fields(&resolved, agent, &view, target.field_transforms());
            let framed = target.frame_artifact(&resolved, mapped, role_body);
            (
                resolved.placement,
                target.emit_artifact(&resolved, "code-reviewer", framed),
            )
        };
        for scope in [Scope::Project, Scope::Package { plugin: None }] {
            let (placement, file) = emit(scope);
            assert_eq!(placement, Placement::Project);
            assert_eq!(
                file.relative_path,
                Path::new(".codex/agents/code-reviewer.toml")
            );
            let text = String::from_utf8(file.contents).unwrap();
            let parsed: toml::Table = toml::from_str(&text).unwrap();
            assert_eq!(parsed["developer_instructions"].as_str(), Some(role_body));
        }

        let packaged = Scope::Package {
            plugin: Some("alpha"),
        };
        let resolved = resolve(agent, host, packaged);
        assert_eq!(resolved.layout.path_template, "roles/{name}.md");
        let (placement, file) = emit(packaged);
        assert_eq!(placement, Placement::Package);
        assert_eq!(file.plugin.as_deref(), Some("alpha"));
        assert_eq!(
            file.relative_path,
            Path::new("plugins/alpha/roles/code-reviewer.md")
        );
        assert!(!file.concatenate);
        assert_eq!(file.contents, role_body.as_bytes());
    }

    #[test]
    fn opencode_agent_emits_to_opencode_agent_path() {
        // opencode's Subagent cell layout is `.opencode/agent/<name>.md` (note the singular
        // `agent/` segment — distinct from the `agents/` used by claude/cursor). Drive a Subagent
        // through the opencode backend and assert the emitted relative path.
        let art = artifact(
            ArtifactKind::Subagent,
            "code-reviewer",
            "You review code.\n",
        );

        let emitted = emit_through_backend("opencode", &art);

        assert_eq!(
            emitted.relative_path,
            Path::new(".opencode/agent/code-reviewer.md"),
            "opencode Subagent must emit to `.opencode/agent/<name>.md` (singular `agent/`)",
        );
        assert!(
            !emitted.concatenate,
            "an opencode Subagent is its own file (merge=false), not a merged document section",
        );
    }

    #[test]
    fn codex_skill_emits_to_agent_skills_path() {
        // codex Skills follow the Agent Skills standard layout `.agents/skills/<name>/SKILL.md`
        // (NOT codex's own `.codex/` tree). Drive a Skill through the codex backend and assert the
        // emitted relative path comes from that matrix template.
        let art = artifact(ArtifactKind::Skill, "safe-deleter", "# Safe deleter\n");

        let emitted = emit_through_backend("codex", &art);

        assert_eq!(
            emitted.relative_path,
            Path::new(".agents/skills/safe-deleter/SKILL.md"),
            "codex Skill must emit to the Agent Skills `.agents/skills/<name>/SKILL.md` path",
        );
        assert!(
            !emitted.concatenate,
            "a codex Skill is its own file (merge=false)",
        );
    }

    #[test]
    fn opencode_skill_emits_to_opencode_skills_path() {
        // Symmetry guard for the opencode Skill cell: `.opencode/skills/<name>/SKILL.md`. Together
        // with the agent-path test this proves the opencode backend is driven entirely by its
        // matrix layout, not a hardcoded claude-style path.
        let art = artifact(ArtifactKind::Skill, "safe-deleter", "# Safe deleter\n");

        let emitted = emit_through_backend("opencode", &art);

        assert_eq!(
            emitted.relative_path,
            Path::new(".opencode/skills/safe-deleter/SKILL.md"),
            "opencode Skill must emit to `.opencode/skills/<name>/SKILL.md`",
        );
    }
}

#[cfg(test)]
mod workspace_backend_tests {
    use super::{all_targets, target_by_id, target_for_host};
    use weaft_hosts::capability;

    #[test]
    fn target_by_id_resolves_antigravity_and_base_pi() {
        for id in ["antigravity", "pi"] {
            let backend = target_by_id(id).unwrap_or_else(|| panic!("missing target {id}"));
            assert_eq!(backend.id(), id);
            assert_eq!(backend.capabilities().id, id);
        }
        let base = target_by_id("pi").expect("base Pi target");
        assert!(!base.capabilities().supports_subagents);
        let enabled = target_for_host(&capability::PI_SUBAGENTS).expect("Pi extension target");
        assert_eq!(enabled.id(), base.id());
        assert!(enabled.capabilities().supports_subagents);
    }

    #[test]
    fn all_targets_has_registry_order_with_pi_appended() {
        let target_ids: Vec<_> = all_targets().iter().map(|target| target.id()).collect();
        assert_eq!(target_ids, capability::known_ids());
        assert!(target_ids.ends_with(&["antigravity", "pi"]));
    }
}
