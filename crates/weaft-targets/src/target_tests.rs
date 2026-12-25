//! Backends driven through the real pipeline, and the trait's defaults.

use crate::emitted::EmittedFile;
use crate::package::PluginPackage;
use crate::registry::target_by_id;
use crate::target::Target;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weaft_core::ir::PluginManifest;
use weaft_core::ir::{Artifact, ArtifactMeta, Project, ProjectInfo, Targets};
use weaft_core::pipeline::map::map_fields;
use weaft_core::pipeline::overrides::{OverrideView, select};
use weaft_core::pipeline::resolve::{Scope, resolve};
use weaft_core::render::{RenderCtx, render};
use weaft_hosts::capability::{CLAUDE_CODE, HostCapabilities};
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
fn emit_through_backend(id: &str, art: &Artifact) -> EmittedFile {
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
    let view = select(agent, host.id, declared, &params).unwrap();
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

#[test]
fn a_backend_reusing_built_in_capabilities_emits_no_package_files_by_default() {
    struct Acme;
    impl Target for Acme {
        fn capabilities(&self) -> &'static HostCapabilities {
            &CLAUDE_CODE
        }
    }
    let manifest = PluginManifest::default();
    let package = PluginPackage {
        name: "kit",
        manifest: &manifest,
        icon_path: None,
        files: vec!["plugins/kit/skills/a/SKILL.md".into()],
        inline: Vec::new(),
    };

    let files = Acme.package_files(&CLAUDE_CODE, &[package], None).unwrap();

    assert_eq!(files.len(), 0);
}

/// Render, select, map, frame and emit one project artifact for a backend, as the build driver does.
fn compile_project_artifact(
    project: &Project,
    target_id: &str,
    kind: ArtifactKind,
    name: &str,
) -> String {
    let artifact = project
        .artifacts
        .iter()
        .find(|a| a.kind == kind && a.frontmatter.name == name)
        .unwrap_or_else(|| panic!("{kind:?} artifact `{name}` must exist"));
    let declared = &project.info.parameters;
    let params = weaft_core::params::resolve(declared, &[]).unwrap();
    let target = target_by_id(target_id).expect("target exists");
    let host = target.capabilities();
    let ctx = RenderCtx::for_unit(project.units()[0], host, &params);
    let body = render(artifact, &ctx).unwrap();
    let view = select(artifact, host.id, declared, &params).unwrap();
    let resolved = resolve(artifact, host, Scope::Project);
    let mapped = map_fields(&resolved, artifact, &view, target.field_transforms());
    let framed = target.frame_artifact(&resolved, mapped, &body);
    let file = target.emit_artifact(&resolved, &artifact.frontmatter.name, framed);
    String::from_utf8(file.contents).unwrap()
}

#[test]
fn agents_md_plain_markdown_emits_exactly_one_trailing_newline() {
    let info: ProjectInfo =
        yaml_serde::from_str("name: newline-fixture\nversion: 0.1.0\n").unwrap();
    let project = Project {
        info,
        artifacts: vec![artifact(
            ArtifactKind::Skill,
            "newlines",
            "Hello {{ project.name }} \n\t\n\n",
        )],
        root: PathBuf::from("fixture"),
        collection: None,
        warnings: Vec::new(),
    };
    let out = compile_project_artifact(&project, "agents-md", ArtifactKind::Skill, "newlines");
    assert_eq!(out.as_bytes(), b"Hello newline-fixture\n");
}

/// The same instruction compiled for two hosts must differ (claude `CLAUDE.md` names "Claude Code",
/// agents-md names the generic host) — the new kind also branches on the capability matrix.
#[test]
fn instruction_differs_across_hosts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart");
    let project = weaft_core::parse::load_project(&root).unwrap();
    let compile = |target_id| {
        compile_project_artifact(&project, target_id, ArtifactKind::Instruction, "overview")
    };
    let claude = compile("claude-code");
    let agents = compile("agents-md");
    assert!(
        claude.contains("You are working under **Claude Code**."),
        "{claude}"
    );
    assert!(
        agents.contains("You are working under **AGENTS.md (generic)**."),
        "{agents}"
    );
}
