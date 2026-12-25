//! The opencode and codex backends + their registration.
//!
//! These tests pin the `opencode` and `codex` [`Target`] impls and their entries in [`target_by_id`] / [`all_targets`]. They
//! drive the *real* pipeline through the backend a host id resolves to — `resolve` →
//! [`map_fields`] → [`Target::frame_artifact`] → [`Target::emit_artifact`] — so each one exercises the
//! backend's id, its `capabilities()` matrix cell, its `field_transforms()`, and the matrix-driven
//! emit path.
//!
//! Both backends must be registered in the same order as [`weaft_hosts::capability::all`].
//!
//! Note: the two codex hard-byte cli tests in `weaft-cli/tests/cli_tests.rs` cover the
//! `merge_and_check` byte path; these are disjoint backend-behavior tests (registration, TOML
//! framing of the codex subagent, and the opencode/codex layout paths).

use super::{all_targets, target_by_id, target_for_host};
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
fn registry_lists_a_matching_backend_for_every_host_in_capability_order() {
    // ADR-0003 parallel slices: `all_targets` must follow `capability::all` order, and each
    // registry key must join its backend to the capability matrix of the same id.
    let target_ids: Vec<_> = all_targets().iter().map(|target| target.id()).collect();
    assert_eq!(target_ids, capability::known_ids());
    for host in capability::all() {
        let backend = target_by_id(host.id)
            .unwrap_or_else(|| panic!("target_by_id({:?}) must resolve", host.id));
        assert_eq!(backend.id(), host.id);
        assert_eq!(backend.capabilities().id, host.id);
    }
    let base = target_by_id("pi").expect("base Pi target");
    assert!(!base.capabilities().supports_subagents);
    let enabled = target_for_host(&capability::PI_SUBAGENTS).expect("Pi extension target");
    assert_eq!(enabled.id(), base.id());
    assert!(enabled.capabilities().supports_subagents);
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
    let parsed: toml::Table = toml::from_str(&text)
        .unwrap_or_else(|e| panic!("codex subagent output must be valid TOML: {e}\n---\n{text}"));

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
