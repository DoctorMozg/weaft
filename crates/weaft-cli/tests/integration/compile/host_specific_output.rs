use super::*;

/// Render + emit an instruction for a target and return the merged file's text.
fn instruction_output(target_id: &str, instruction_name: &str) -> String {
    compile_artifact(target_id, ArtifactKind::Instruction, instruction_name)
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
    let claude = instruction_output("claude-code", "overview");
    let agents = instruction_output("agents-md", "overview");
    assert!(
        claude.contains("You are working under **Claude Code**."),
        "{claude}"
    );
    assert!(
        agents.contains("You are working under **AGENTS.md (generic)**."),
        "{agents}"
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
                when: None,
                kind_override: None,
                fields: Default::default(),
            },
            body: body.into(),
            source_path: project.root.join("ctx.md"),
        };
        let ctx = RenderCtx::for_unit(project.units()[0], host, &params);
        render::render(&artifact, &ctx).unwrap()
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
            when: None,
            kind_override: None,
            fields: Default::default(),
        },
        body: "{% for row in host.kind.field_map %}{% if row.emitted == \"mainAgent\" %}{{ row.canonical }};{% endif %}{% endfor %}".into(),
        source_path: project.root.join("ctx.md"),
    };
    let ctx = RenderCtx::for_unit(project.units()[0], host, &params);
    let rendered = render::render(&artifact, &ctx).unwrap();
    assert_eq!(rendered.trim(), r#"{"top_level": "main_agent"};"#);
}

#[test]
fn direct_codex_dispatch_reports_authored_file_caller_and_host() {
    use weaft_hosts::capability::CODEX;

    let (_scratch, project) = newline_fixture("{{ dispatch('reviewer') }}\n", &[]);
    let mut artifact = find_artifact(&project, ArtifactKind::Skill, "newlines").clone();
    artifact.frontmatter.name = "entry-caller".into();
    let params = defaults(&project);
    let ctx = RenderCtx::for_unit(project.units()[0], &CODEX, &params);
    let error = render::render(&artifact, &ctx).expect_err("Codex dispatch needs role lookup");
    let message = describe_dispatch_error(&error).replace('\\', "/");
    for detail in [
        "codex",
        "skills/newlines/SKILL.md",
        "entry-caller",
        "dispatch",
    ] {
        assert!(message.contains(detail), "{message}");
    }
    assert!(message.contains("missing role lookup context"), "{message}");
}
