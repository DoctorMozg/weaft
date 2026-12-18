//! Snapshot tests proving capability-aware compilation: one source artifact compiled to
//! two targets must differ *meaningfully* (the launch demo and the subagent demo).
//!
//! These helpers drive the generic v2 pipeline directly — find the kind-tagged
//! artifact, then `resolve → render → map_fields → frame_artifact → emit_artifact` — exactly
//! as the build driver does. The `.snap` files pin the current rendered output byte for byte.

use std::fs;
use std::path::PathBuf;
use weaft_core::compile::{self, RenderCtx};
use weaft_core::ir::Artifact;
use weaft_core::overrides::select;
use weaft_core::params::{self, ParamValues};
use weaft_core::parse;
use weaft_core::pipeline::map::map_fields;
use weaft_core::pipeline::resolve::{Scope, resolve};
use weaft_hosts::capability::{AGENTS_MD, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_targets::target_by_id;

fn example_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart")
}

fn project() -> weaft_core::ir::Project {
    parse::load_project(&example_root()).expect("load quickstart project")
}

/// Resolve declared parameter defaults, as `weaft build` does.
fn defaults(project: &weaft_core::ir::Project) -> ParamValues {
    params::resolve(&project.info.parameters, &[]).unwrap()
}

/// Find the artifact of `kind` named `name` in the parsed project.
fn find_artifact<'a>(
    project: &'a weaft_core::ir::Project,
    kind: ArtifactKind,
    name: &str,
) -> &'a Artifact {
    project
        .artifacts
        .iter()
        .find(|a| a.kind == kind && a.frontmatter.name == name)
        .unwrap_or_else(|| panic!("{kind:?} artifact `{name}` must exist"))
}

/// Drive the generic pipeline for one artifact on one target and return the emitted file's text.
/// Mirrors the build driver: resolve → render → `map_fields` → `frame_artifact` →
/// `emit_artifact`.
fn compile_artifact(target_id: &str, kind: ArtifactKind, name: &str) -> String {
    compile_project_artifact(&project(), target_id, kind, name)
}

fn compile_project_artifact(
    project: &weaft_core::ir::Project,
    target_id: &str,
    kind: ArtifactKind,
    name: &str,
) -> String {
    let target = target_by_id(target_id).expect("target exists");
    let host = target.capabilities();
    let artifact = find_artifact(project, kind, name);
    let resolved = resolve(artifact, host, Scope::Project);
    let body = render_project_artifact(project, artifact, host);
    let view = select(
        artifact,
        host.id,
        &project.info.parameters,
        &defaults(project),
    )
    .unwrap();
    let mapped = map_fields(&resolved, artifact, &view, target.field_transforms());
    let framed = target.frame_artifact(&resolved, mapped, &body);
    let file = target.emit_artifact(&resolved, &artifact.frontmatter.name, framed);
    String::from_utf8(file.contents).unwrap()
}

fn render_project_artifact(
    project: &weaft_core::ir::Project,
    artifact: &Artifact,
    host: &HostCapabilities,
) -> String {
    let params = defaults(project);
    let ctx = RenderCtx::for_unit(project.units()[0], host, &params);
    compile::render(artifact, &ctx).unwrap()
}

/// Render + emit a skill for a target and return the primary file's text.
fn skill_output(target_id: &str, skill_name: &str) -> String {
    compile_artifact(target_id, ArtifactKind::Skill, skill_name)
}

/// Render + emit a subagent for a target and return the primary file's text.
fn agent_output(target_id: &str, agent_name: &str) -> String {
    compile_artifact(target_id, ArtifactKind::Subagent, agent_name)
}

/// Render + emit an instruction for a target and return the merged file's text.
fn instruction_output(target_id: &str, instruction_name: &str) -> String {
    compile_artifact(target_id, ArtifactKind::Instruction, instruction_name)
}

fn newline_fixture(
    body: &str,
    includes: &[(&str, &str)],
) -> (tempfile::TempDir, weaft_core::ir::Project) {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    fs::write(
        root.join("weaft.yaml"),
        "name: newline-fixture\nversion: 0.1.0\n",
    )
    .unwrap();
    let skill = root.join("skills/newlines");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        format!("---\nname: newlines\ndescription: Newline fixture.\n---\n{body}"),
    )
    .unwrap();
    for (path, contents) in includes {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }

    let project = parse::load_project(root).unwrap();
    (scratch, project)
}

fn render_newline_fixture(body: &str, includes: &[(&str, &str)]) -> String {
    let (_scratch, project) = newline_fixture(body, includes);
    let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");
    render_project_artifact(&project, skill, &AGENTS_MD)
}

#[test]
fn phase_include_preserves_trailing_newlines_inside_skill() {
    let out = render_newline_fixture(
        "Before\n{% include \"phases/step.md\" %}After",
        &[(
            "skills/newlines/phases/step.md",
            "Phase {{ project.name }}\n\n",
        )],
    );
    assert_eq!(out.as_bytes(), b"Before\nPhase newline-fixture\n\nAfter");
}

#[test]
fn fragment_includes_preserve_authored_trailing_newlines_inside_skill() {
    let out = render_newline_fixture(
        "Before\n{% include \"fragments/spaced.md\" %}{% include \"fragments/inline.md\" %}After",
        &[
            ("fragments/spaced.md", "Shared {{ project.name }}\n\n"),
            ("fragments/inline.md", "Inline "),
        ],
    );
    assert_eq!(
        out.as_bytes(),
        b"Before\nShared newline-fixture\n\nInline After"
    );
}

#[test]
fn captured_template_newlines_match_across_line_endings() {
    let body = concat!(
        "{% set phase %}{% include \"phases/step.md\" %}{% endset %}",
        "{% set fragment %}{% include \"fragments/step.md\" %}{% endset %}",
        "{% set root %}Root\n{% endset %}",
        "{{ phase | length }},{{ fragment | length }},{{ root | length }}\n",
    );
    for ending in ["\n", "\r\n"] {
        let body = body.replace('\n', ending);
        let phase = format!("Phase{ending}");
        let fragment = format!("Fragment{ending}");
        let out = render_newline_fixture(
            &body,
            &[
                ("skills/newlines/phases/step.md", &phase),
                ("fragments/step.md", &fragment),
            ],
        );
        assert_eq!(out, "6,9,5\n", "line ending: {ending:?}");
    }
}

#[test]
fn root_template_preserves_its_trailing_newline() {
    let out = render_newline_fixture("Hello {{ project.name }}\n", &[]);
    assert_eq!(out.as_bytes(), b"Hello newline-fixture\n");
}

#[test]
fn explicit_trim_operators_remove_whitespace_and_final_newlines() {
    let out = render_newline_fixture("{% if true -%}\n  Trimmed \n{%- endif -%}\n\n", &[]);
    assert_eq!(out.as_bytes(), b"Trimmed");
}

#[test]
fn agents_md_plain_markdown_emits_exactly_one_trailing_newline() {
    let (_scratch, project) = newline_fixture("Hello {{ project.name }} \n\t\n\n", &[]);
    let out = compile_project_artifact(&project, "agents-md", ArtifactKind::Skill, "newlines");
    assert_eq!(out.as_bytes(), b"Hello newline-fixture\n");
}

#[test]
fn safe_deleter_claude_code() {
    insta::assert_snapshot!(skill_output("claude-code", "safe-deleter"));
}

#[test]
fn safe_deleter_cursor() {
    insta::assert_snapshot!(skill_output("cursor", "safe-deleter"));
}

#[test]
fn hello_agents_md() {
    insta::assert_snapshot!(skill_output("agents-md", "hello"));
}

#[test]
fn code_reviewer_claude_code() {
    insta::assert_snapshot!(agent_output("claude-code", "code-reviewer"));
}

#[test]
fn code_reviewer_cursor() {
    insta::assert_snapshot!(agent_output("cursor", "code-reviewer"));
}

/// The two demos must actually differ — guard against a regression that collapses them.
#[test]
fn targets_produce_different_output() {
    assert_ne!(
        skill_output("claude-code", "safe-deleter"),
        skill_output("cursor", "safe-deleter"),
        "skill output should differ across targets"
    );
    assert_ne!(
        agent_output("claude-code", "code-reviewer"),
        agent_output("cursor", "code-reviewer"),
        "subagent output should differ across targets"
    );
}

// --- New-kind and new-host snapshots ---
//
// The five snapshots above pin the v1 artifacts on the three v1 hosts (byte-preserved across the
// matrix migration). The four below extend coverage to a NEW kind (the `overview` instruction) and
// two NEW hosts (opencode, codex) so the demo proves *meaningful* per-host, per-format divergence:
// the same source compiles to plain Markdown (claude `CLAUDE.md`), YAML-frontmatter Markdown
// (opencode `SKILL.md`), and a TOML document (codex subagent).

/// New kind: the `overview` instruction renders to claude-code's `CLAUDE.md` as plain Markdown
/// (no frontmatter), with `{{ project.name }}` / `{{ host.display_name }}` interpolated.
#[test]
fn overview_instruction_claude_code() {
    insta::assert_snapshot!(instruction_output("claude-code", "overview"));
}

/// New host: the `safe-deleter` skill on opencode — YAML frontmatter at the
/// `.opencode/skills/<name>/SKILL.md` layout, distinct from the claude/cursor skill shapes.
#[test]
fn safe_deleter_opencode() {
    insta::assert_snapshot!(skill_output("opencode", "safe-deleter"));
}

/// New host + new format: the `code-reviewer` subagent on codex is a TOML document carrying the
/// rendered body under `developer_instructions` — the multi-format proof.
#[test]
fn code_reviewer_codex() {
    insta::assert_snapshot!(agent_output("codex", "code-reviewer"));
}

/// ADR-0008: an opencode subagent carries `mode: subagent` (opencode defaults an omitted mode to
/// `all`), keeps `description`/`model`, and omits `name` (filename-derived) and the Claude `tools`.
#[test]
fn code_reviewer_opencode() {
    let out = agent_output("opencode", "code-reviewer");
    let frontmatter = out
        .split("---")
        .nth(1)
        .expect("opencode subagent has frontmatter");
    assert!(frontmatter.contains("mode: subagent"), "{out}");
    assert!(frontmatter.contains("description:"), "{out}");
    assert!(frontmatter.contains("model:"), "{out}");
    assert!(!frontmatter.contains("name:"), "{out}");
    assert!(!frontmatter.contains("tools:"), "{out}");
    insta::assert_snapshot!(out);
}

/// The same instruction compiled for two hosts must differ (claude `CLAUDE.md` names "Claude Code",
/// agents-md names the generic host) — the new kind also branches on the capability matrix.
#[test]
fn instruction_differs_across_hosts() {
    assert_ne!(
        instruction_output("claude-code", "overview"),
        instruction_output("agents-md", "overview"),
        "instruction output should differ across targets (host.display_name branch)"
    );
}

/// Pins the serialized `host` context of every registered host for each prose kind, plus the
/// `project` context of the quickstart, before the plugin-scope matrix change (ADR-0013). A flat
/// project must keep this context byte-for-byte in both feature modes.
#[test]
fn template_context_flat_project() {
    use std::fmt::Write as _;
    use weaft_core::ir::{ArtifactMeta, Targets};

    let project = project();
    let params = defaults(&project);
    let mut out = String::new();
    let render = |kind: ArtifactKind, body: &str, host| {
        let artifact = Artifact {
            kind,
            frontmatter: ArtifactMeta {
                name: "ctx".into(),
                description: "context probe".into(),
                targets: Targets::default(),
                kind_override: None,
                fields: Default::default(),
            },
            body: body.into(),
            source_path: project.root.join("ctx.md"),
        };
        let ctx = RenderCtx::for_unit(project.units()[0], host, &params);
        compile::render(&artifact, &ctx).unwrap()
    };
    for host in weaft_hosts::capability::all() {
        for kind in [
            ArtifactKind::Skill,
            ArtifactKind::Subagent,
            ArtifactKind::Instruction,
        ] {
            let rendered = render(kind, "{{ host }}", host);
            writeln!(out, "## {} {kind:?}\n{rendered}", host.id).unwrap();
        }
    }
    let first = weaft_hosts::capability::all()[0];
    let ctx = render(ArtifactKind::Skill, "{{ project }}", first);
    writeln!(out, "## project\n{ctx}").unwrap();
    insta::assert_snapshot!(out);
}

/// The Antigravity subagent's `mainAgent` row reads the top-level `main_agent` source field.
#[test]
fn antigravity_subagent_field_map_reads_main_agent_from_the_top_level() {
    use weaft_core::ir::{ArtifactMeta, Targets};

    let project = project();
    let params = defaults(&project);
    let host = weaft_hosts::capability::by_id("antigravity").unwrap();
    let artifact = Artifact {
        kind: ArtifactKind::Subagent,
        frontmatter: ArtifactMeta {
            name: "ctx".into(),
            description: "context probe".into(),
            targets: Targets::default(),
            kind_override: None,
            fields: Default::default(),
        },
        body: "{% for row in host.kind.field_map %}{% if row.emitted == \"mainAgent\" %}{{ row.canonical }};{% endif %}{% endfor %}".into(),
        source_path: project.root.join("ctx.md"),
    };
    let ctx = RenderCtx::for_unit(project.units()[0], host, &params);
    let rendered = compile::render(&artifact, &ctx).unwrap();
    assert_eq!(rendered.trim(), r#"{"top_level": "main_agent"};"#);
}
