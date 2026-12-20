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
                when: None,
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
            when: None,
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

fn describe_dispatch_error(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        text.push('\n');
        text.push_str(&error.to_string());
        cause = error.source();
    }
    text
}

#[test]
fn direct_codex_dispatch_reports_authored_file_caller_and_host() {
    use weaft_hosts::capability::CODEX;

    let (_scratch, project) = newline_fixture("{{ dispatch('reviewer') }}\n", &[]);
    let mut artifact = find_artifact(&project, ArtifactKind::Skill, "newlines").clone();
    artifact.frontmatter.name = "entry-caller".into();
    let params = defaults(&project);
    let ctx = RenderCtx::for_unit(project.units()[0], &CODEX, &params);
    let error = compile::render(&artifact, &ctx).expect_err("Codex dispatch needs role lookup");
    let message = describe_dispatch_error(&error).replace('\\', "/");
    for detail in [
        "codex",
        "skills/newlines/SKILL.md",
        "entry-caller",
        "dispatch",
    ] {
        assert!(message.contains(detail), "{message}");
    }
    assert!(
        message.contains("lookup") || message.contains("context"),
        "{message}"
    );
}

mod dispatch_contract {
    use super::*;
    use std::path::Path;
    use weaft_core::companions;
    use weaft_core::compile::CompanionRender;
    use weaft_core::dispatch::RoleLookup;
    use weaft_core::ir::{Project, Unit};
    use weaft_hosts::capability::{self, CODEX, PluginCell};
    use weaft_hosts::rules::{WLC001, WLC017};

    struct CollectionFixture(tempfile::TempDir);

    impl CollectionFixture {
        fn new() -> Self {
            let fixture = Self(tempfile::tempdir().unwrap());
            fixture.file(
                "weaft.yaml",
                "name: dispatch-fixture\nversion: 0.1.0\nplugins_dir: plugins\n\
                 targets: {supported: [codex, claude-code]}\n\
                 marketplace: {name: local-market, owner: {name: Test}}\n",
            );
            fixture
        }

        fn file(&self, path: &str, contents: &str) {
            let path = self.0.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }

        fn skill(&self, body: &str) {
            self.file(
                "plugins/alpha/skills/entry/SKILL.md",
                &format!("---\nname: entry\ndescription: Dispatch fixture.\n---\n{body}"),
            );
        }

        fn role(&self, owner: &str, name: &str, extra_metadata: &str, body: &str) {
            self.file(
                &format!("plugins/{owner}/agents/{name}.md"),
                &format!("---\nname: {name}\ndescription: Test role.\n{extra_metadata}---\n{body}"),
            );
        }

        fn load(&self) -> Project {
            parse::load_project(self.0.path()).unwrap()
        }
    }

    fn package_codex() -> HostCapabilities {
        let mut host = CODEX;
        host.kinds.0[ArtifactKind::Subagent.index()].plugin =
            PluginCell::reference_file("roles/{name}.md");
        host
    }

    fn alpha(project: &Project) -> Unit<'_> {
        project
            .units()
            .into_iter()
            .find(|unit| unit.plugin_name() == Some("alpha"))
            .unwrap()
    }

    fn entry(unit: Unit<'_>) -> &Artifact {
        unit.artifacts()
            .iter()
            .find(|artifact| artifact.frontmatter.name == "entry")
            .unwrap()
    }

    fn markdown(output: CompanionRender) -> String {
        let CompanionRender::Emitted { bytes, .. } = output else {
            panic!("dispatch Markdown must render")
        };
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn project_codex_dispatch_uses_native_role_and_signed_spawn_controls() {
        let (_scratch, project) = newline_fixture(
            "{{ dispatch('reviewer') }}\n",
            &[(
                "agents/reviewer.md",
                "---\nname: reviewer\ndescription: Test role.\n---\nReview the change.\n",
            )],
        );
        let unit = project.units()[0];
        let params = defaults(&project);
        let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
        let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
        let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");
        let rendered = compile::render_scoped(skill, &ctx, &lookup).unwrap();
        assert_codex_dispatch(&rendered, LaunchRoute::Native("reviewer"), None, None);
    }

    #[test]
    fn project_codex_dispatch_preserves_both_effective_native_pins() {
        let (_scratch, project) = newline_fixture(
            "{{ dispatch('reviewer') }}\n",
            &[
                (
                    "weaft.yaml",
                    "name: native-fixture\nversion: 0.1.0\nparameters: {deep: {type: bool, default: true}}\n",
                ),
                (
                    "agents/reviewer.md",
                    "---\nname: reviewer\ndescription: Test role.\n\
                     targets: {codex: {model: \"fixture`-native-\\\"model\\\\path\\u0001end\", model_reasoning_effort: low, when: {deep: {model_reasoning_effort: high}}}}\n\
                     ---\nReview the change.\n",
                ),
            ],
        );
        let unit = project.units()[0];
        let params = defaults(&project);
        let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
        let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
        let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");

        let rendered = compile::render_scoped(skill, &ctx, &lookup).unwrap();

        assert_codex_dispatch(
            &rendered,
            LaunchRoute::Native("reviewer"),
            Some("fixture`-native-\"model\\path\u{1}end"),
            Some("high"),
        );
    }

    #[test]
    fn project_codex_lookup_rejects_missing_native_role_with_caller_context() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        for (path, contents) in [
            (
                "weaft.yaml",
                "name: native-lookup-fixture\nversion: 0.1.0\ntargets: {supported: [codex]}\n",
            ),
            (
                "agents/reviewer.md",
                "---\nname: reviewer\ndescription: Test role.\n---\nReview the change.\n",
            ),
            (
                "skills/native-lookup.md",
                "---\nname: project-lookup-caller\ndescription: Dispatch fixture.\n---\n\
                 {{ dispatch('reviewer') }}\n",
            ),
        ] {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, contents).unwrap();
        }
        let project = parse::load_project(root).unwrap();
        let unit = project.units()[0];
        let params = defaults(&project);
        let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
        let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
        let mut caller =
            find_artifact(&project, ArtifactKind::Skill, "project-lookup-caller").clone();

        let rendered = compile::render_scoped(&caller, &ctx, &lookup).unwrap();
        assert_codex_dispatch(&rendered, LaunchRoute::Native("reviewer"), None, None);

        caller.body = "{{ dispatch('unregistered-review-role') }}\n".into();

        let error = compile::render_scoped(&caller, &ctx, &lookup)
            .expect_err("the native role must be declared on the project");
        let message = describe_dispatch_error(&error).replace('\\', "/");
        for detail in [
            "codex",
            "skills/native-lookup.md",
            "project-lookup-caller",
            "unregistered-review-role",
        ] {
            assert!(message.contains(detail), "{message}");
        }
        assert!(
            ["missing", "unknown", "not found"]
                .iter()
                .any(|reason| message.contains(reason)),
            "{message}"
        );
    }

    #[derive(Clone, Copy)]
    enum LaunchRoute<'a> {
        Native(&'a str),
        ContainingSkill(&'a str),
        Handoff(&'a str),
    }

    fn expected_route_prompt(route: LaunchRoute<'_>) -> String {
        let (root, role) = match route {
            LaunchRoute::Native(_) => {
                return "Put the task and its allowed inputs in `message`.\n\n".to_owned();
            },
            LaunchRoute::ContainingSkill(role) => (
                "Find and verify the installed package root from the containing skill directory.",
                role,
            ),
            LaunchRoute::Handoff(role) => (
                "Use the verified installed package root supplied as an explicit allowed input.",
                role,
            ),
        };
        format!(
            "{root} Read the complete role prompt from `roles/{role}.md` under that root. \
             Include the complete installed role prompt in `message` and pass the verified \
             installed package root as an explicit allowed input in the same message.\n\n"
        )
    }

    fn expected_codex_dispatch(
        route: LaunchRoute<'_>,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> String {
        use std::fmt::Write as _;

        let mut expected = expected_route_prompt(route);
        let mut fields = match route {
            LaunchRoute::Native(role) => format!(", \"agent_type\": \"{role}\""),
            _ => String::new(),
        };
        for (key, value) in [("model", model), ("reasoning_effort", effort)] {
            if let Some(value) = value {
                let encoded = serde_json::to_string(value)
                    .unwrap()
                    .replace('`', "\\u0060");
                write!(fields, ", \"{key}\": {encoded}").unwrap();
            }
        }
        expected.push_str(
            "Before launching, stop if any of the following applies and report the specific reason. \
             For mandatory isolation, also report `isolation: unavailable` and keep the review gate pending.\n\n\
             - The exposed schema cannot start with fresh history.\n\
             - `message` is unavailable.\n\
             - The v2 schema lacks `task_name`.\n",
        );
        if matches!(route, LaunchRoute::Native(_)) {
            expected.push_str(
                "- `agent_type` is unavailable or cannot select the named native role.\n",
            );
        } else {
            expected.push_str(
                "- The installed package root cannot be verified.\n\
                 - The complete installed role prompt cannot be obtained.\n",
            );
        }
        for (key, value) in [("model", model), ("reasoning_effort", effort)] {
            if value.is_some() {
                writeln!(
                    expected,
                    "- The requested `{key}` cannot be supplied or the provider rejects it."
                )
                .unwrap();
            }
        }
        write!(
            expected,
            "\nUse the launch that matches the exposed `spawn_agent` schema. Replace `<message>` \
             with the task message and `<task-name>` with a unique task name.\n\n\
             - v1: `{{\"message\": \"<message>\", \"fork_context\": false{fields}}}`\n\
             - v2: `{{\"message\": \"<message>\", \"task_name\": \"<task-name>\", \"fork_turns\": \"none\"{fields}}}`"
        )
        .unwrap();
        expected
    }

    fn assert_codex_dispatch(
        rendered: &str,
        route: LaunchRoute<'_>,
        model: Option<&str>,
        effort: Option<&str>,
    ) {
        let expected = expected_codex_dispatch(route, model, effort);
        for prefix in ["- v1: `", "- v2: `"] {
            assert_eq!(
                launch_json(rendered, prefix),
                launch_json(&expected, prefix)
            );
        }
        assert_eq!(rendered.trim_matches('\n'), expected);
    }

    fn launch_json(rendered: &str, prefix: &str) -> serde_json::Value {
        let example = rendered
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .unwrap();
        let (json, tail) = example.split_once('`').unwrap();
        assert_eq!(
            tail, "",
            "one Markdown code span must hold the complete JSON"
        );
        serde_json::from_str(json).unwrap()
    }

    fn rendered_walk_fixture() -> CollectionFixture {
        let fixture = CollectionFixture::new();
        fixture.file(
            "plugins/alpha/plugin.yaml",
            "dependencies: [beta@local-market]\nparameters: {caller_mode: {type: string, default: caller-default}}\n",
        );
        fixture.file(
            "plugins/beta/plugin.yaml",
            "dependencies: [gamma]\nparameters: {mode: {type: string, default: dependency-default}}\n",
        );
        fixture.file("plugins/alpha/fragments/origin.j2", "Wrong fragment.\n");
        fixture.file("plugins/beta/fragments/origin.j2", "Source fragment.\n");
        fixture.skill(
            "{% set own = 'first' %}{{ dispatch(own) }}\n\
             {% if false %}{{ dispatch('beta:unused') }}{% endif %}\n\
             Next entry dispatch.\n\
             {{ dispatch('ahead') }}\n\
             Next entry dispatch.\n\
             {{ dispatch('beta@local-market:second') }}\n",
        );
        fixture.role(
            "alpha",
            "first",
            "",
            "Own installed prompt.\nCaller mode: {{ params.caller_mode }}.\n\
             {{ ask('Role clarification?') }}\n{{ dispatch('beta:second') }}\n",
        );
        fixture.role("alpha", "ahead", "", "Independent sibling prompt.\n");
        fixture.role(
            "beta",
            "second",
            "",
            "{{ plugin.name }}/{{ params.mode }}/{{ agent.name }}\n\
             {% include 'fragments/origin.j2' %}\n{{ dispatch('gamma:third') }}\n",
        );
        fixture.role("gamma", "third", "", "End of walk.\n");
        fixture.role(
            "beta",
            "unused",
            "targets: {codex: {model: ' rejected-model '}}\n",
            "{{ unreachable_template }}",
        );
        fixture
    }

    #[test]
    fn package_walks_rendered_calls_in_order_and_preserves_source_and_beneficiary() {
        let fixture = rendered_walk_fixture();
        let project = fixture.load();
        let unit = alpha(&project);
        let flags = [params::parse_override("caller_mode=caller-selected").unwrap()];
        let params = params::resolve(&unit.info().parameters, &flags).unwrap();
        let host = package_codex();
        let ctx = RenderCtx::for_unit(unit, &host, &params);
        let lookup = RoleLookup::new(unit, &host, &params, &flags);

        let claims = lookup.claims();
        assert!(claims.iter().any(|role| role.name == "unused"));
        let gamma_source = fixture.0.path().join("plugins/gamma/agents/third.md");
        assert!(
            claims.iter().any(|role| {
                role.owner == Some("gamma")
                    && role.name == "third"
                    && role.source_path == gamma_source
            }),
            "missing transitive Gamma claim for {gamma_source:?}"
        );
        assert!(lookup.reached().is_empty(), "claiming paths must stay lazy");
        assert!(lookup.findings().is_empty());

        let rendered = compile::render_scoped(entry(unit), &ctx, &lookup).unwrap();
        let stages: Vec<_> = rendered.split("Next entry dispatch.").collect();
        let [first, sibling, second] = stages.as_slice() else {
            panic!("expected three distinct entry dispatches: {rendered}");
        };
        for (instructions, role) in [(first, "first"), (sibling, "ahead"), (second, "second")] {
            assert_codex_dispatch(instructions, LaunchRoute::ContainingSkill(role), None, None);
        }
        assert!(lookup.findings().is_empty());

        let reached = lookup.reached();
        let order: Vec<_> = reached.iter().map(|role| role.identity.name).collect();
        assert_eq!(order, ["first", "second", "third", "ahead"]);
        let first_prompt = &reached[0].body;
        let first_launch = first_prompt
            .strip_prefix(
                "Own installed prompt.\nCaller mode: caller-selected.\n\
                 Ask the user before crossing the sandbox boundary; Codex gates approvals itself. \
                 Ask the user: \"Role clarification?\".\n",
            )
            .unwrap_or_else(|| panic!("wrong caller prompt: {first_prompt}"));
        assert_codex_dispatch(first_launch, LaunchRoute::Handoff("second"), None, None);
        let dependency = &reached[1];
        assert_eq!(dependency.identity.owner, Some("beta"));
        assert_eq!(dependency.beneficiary, Some("alpha"));
        assert_eq!(
            dependency.identity.source_path,
            fixture.0.path().join("plugins/beta/agents/second.md")
        );
        let nested_launch = dependency
            .body
            .strip_prefix("beta/dependency-default/second\nSource fragment.\n\n")
            .unwrap_or_else(|| panic!("wrong dependency prompt: {}", dependency.body));
        assert_codex_dispatch(nested_launch, LaunchRoute::Handoff("third"), None, None);
        assert_eq!(reached[2].identity.owner, Some("gamma"));
        assert_eq!(reached[2].body, "End of walk.\n");

        assert_transitive_role_is_not_directly_visible(&fixture, &ctx, &flags);
    }

    fn assert_transitive_role_is_not_directly_visible(
        fixture: &CollectionFixture,
        caller_ctx: &RenderCtx<'_>,
        flags: &[(String, String)],
    ) {
        let host = caller_ctx.host;
        let params = caller_ctx.params;
        // Keep the same dependency edges and role files, changing only Alpha's entry call.
        for requested in ["third", "gamma:third"] {
            fixture.skill(&format!("{{{{ dispatch('{requested}') }}}}\n"));
            let project = fixture.load();
            let unit = alpha(&project);
            let ctx = RenderCtx::for_unit(unit, host, params);
            let lookup = RoleLookup::new(unit, host, params, flags);
            let error = compile::render_scoped(entry(unit), &ctx, &lookup)
                .expect_err("Alpha cannot directly dispatch a dependency declared only by Beta");
            let message = describe_dispatch_error(&error).replace('\\', "/");
            for detail in ["codex", requested, "plugins/alpha/skills/entry/SKILL.md"] {
                assert!(message.contains(detail), "{message}");
            }
            assert!(lookup.reached().is_empty(), "{message}");
        }
    }

    #[test]
    fn own_role_wins_but_a_qualified_declared_dependency_can_be_selected() {
        let fixture = CollectionFixture::new();
        fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
        fixture.role("alpha", "reviewer", "", "Own prompt.\n");
        fixture.role("beta", "reviewer", "", "Dependency prompt.\n");
        fixture.role(
            "alpha",
            "fallback-role",
            "targets: {supported: [claude-code]}\n",
            "Excluded own prompt.\n",
        );
        fixture.role("beta", "fallback-role", "", "Fallback prompt.\n");

        for (requested, owner, body) in [
            ("reviewer", "alpha", "Own prompt.\n"),
            ("beta:reviewer", "beta", "Dependency prompt.\n"),
            ("beta@local-market:reviewer", "beta", "Dependency prompt.\n"),
            ("fallback-role", "beta", "Fallback prompt.\n"),
        ] {
            fixture.skill(&format!("{{{{ dispatch('{requested}') }}}}\n"));
            let project = fixture.load();
            let unit = alpha(&project);
            let params = defaults(&project);
            let host = package_codex();
            let ctx = RenderCtx::for_unit(unit, &host, &params);
            let lookup = RoleLookup::new(unit, &host, &params, &[]);
            compile::render_scoped(entry(unit), &ctx, &lookup).unwrap();
            let reached = lookup.reached();
            assert_eq!(reached.len(), 1);
            assert_eq!(reached[0].identity.owner, Some(owner));
            assert_eq!(reached[0].body, body);
        }
    }

    #[test]
    fn package_rejects_missing_excluded_undeclared_and_ambiguous_roles() {
        let fixture = CollectionFixture::new();
        fixture.file(
            "plugins/alpha/plugin.yaml",
            "dependencies: [beta, gamma, held, shadow@remote-market]\n",
        );
        fixture.file(
            "plugins/held/plugin.yaml",
            "targets: {supported: [claude-code]}\n",
        );
        fixture.role(
            "alpha",
            "local-only",
            "targets: {supported: [claude-code]}\n",
            "Local.\n",
        );
        fixture.role("beta", "shared-role", "", "Beta prompt.\n");
        fixture.role("gamma", "shared-role", "", "Gamma prompt.\n");
        fixture.role("held", "host-only", "", "Host-excluded prompt.\n");
        fixture.role("undeclared", "hidden", "", "Undeclared prompt.\n");
        fixture.role("shadow", "remote-lookalike", "", "Local namesake prompt.\n");

        let unknown = " in this unit or its declared local dependencies";
        let excluded = " is excluded for codex";
        for (requested, reason, suffix) in [
            ("does-not-exist", "unknown role", unknown),
            ("local-only", "role", excluded),
            ("held:host-only", "role", excluded),
            ("undeclared:hidden", "unknown role", unknown),
            (
                "beta@remote-market:shared-role",
                "role",
                " names a nonlocal marketplace",
            ),
            ("remote-lookalike", "unknown role", unknown),
            ("shadow:remote-lookalike", "unknown role", unknown),
            (
                "shadow@local-market:remote-lookalike",
                "unknown role",
                unknown,
            ),
            (
                "shared-role",
                "ambiguous role",
                ": beta:shared-role, gamma:shared-role",
            ),
        ] {
            assert_rejected_package_role(
                &fixture,
                requested,
                &format!("{reason} {requested:?}{suffix}"),
            );
        }
    }

    fn assert_rejected_package_role(fixture: &CollectionFixture, requested: &str, reason: &str) {
        fixture.skill(&format!("{{{{ dispatch('{requested}') }}}}\n"));
        let project = fixture.load();
        let unit = alpha(&project);
        let host = package_codex();
        let params = defaults(&project);
        let ctx = RenderCtx::for_unit(unit, &host, &params);
        let lookup = RoleLookup::new(unit, &host, &params, &[]);
        for role in lookup.claims() {
            assert!(
                !matches!(
                    role.name,
                    "local-only" | "host-only" | "hidden" | "remote-lookalike"
                ),
                "ineligible role {:?} cannot claim a path",
                role.name
            );
        }
        let mut caller = entry(unit).clone();
        caller.frontmatter.name = "lookup-caller".into();
        let error = compile::render_scoped(&caller, &ctx, &lookup)
            .expect_err("unresolved role must fail the dispatch site");
        let message = describe_dispatch_error(&error).replace('\\', "/");
        for detail in ["codex", "skills/entry/SKILL.md", "lookup-caller", requested] {
            assert!(message.contains(detail), "{requested}: {message}");
        }
        assert!(message.contains(reason), "{message}");
        assert!(lookup.reached().is_empty(), "{requested}: {message}");
    }

    #[test]
    fn package_rejects_a_rendered_cycle_with_both_roles_named() {
        let fixture = CollectionFixture::new();
        fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
        fixture.file("plugins/beta/plugin.yaml", "dependencies: [alpha]\n");
        fixture.skill("{{ dispatch('first') }}\n");
        fixture.role("alpha", "first", "", "{{ dispatch('beta:second') }}\n");
        fixture.role("beta", "second", "", "{{ dispatch('alpha:first') }}\n");
        let project = fixture.load();
        let unit = alpha(&project);
        let host = package_codex();
        let params = defaults(&project);
        let ctx = RenderCtx::for_unit(unit, &host, &params);
        let lookup = RoleLookup::new(unit, &host, &params, &[]);
        let error = compile::render_scoped(entry(unit), &ctx, &lookup).unwrap_err();
        let message = describe_dispatch_error(&error).replace('\\', "/");
        for detail in ["codex", "cycle", "first", "second", "beta/agents/second.md"] {
            assert!(message.contains(detail), "{message}");
        }
    }

    fn independent_pins_fixture() -> CollectionFixture {
        let fixture = CollectionFixture::new();
        fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
        fixture.file(
            "plugins/beta/plugin.yaml",
            "parameters: {deep: {type: bool, default: true}}\n",
        );
        fixture.role(
            "beta",
            "model-only",
            "targets: {codex: {model: gpt-6.2-sol}}\n",
            "Model prompt.\n",
        );
        fixture.role(
            "beta",
            "effort-only",
            "model: opus\ntargets:\n  codex:\n    when:\n      deep: {model_reasoning_effort: xhigh}\n",
            "Effort prompt.\n",
        );
        fixture.role(
            "beta",
            "both-pins",
            "targets: {codex: {model: fixture-review-model, model_reasoning_effort: low, when: {deep: {model_reasoning_effort: medium}}}}\n",
            "Both pins prompt.\n",
        );
        fixture.skill(
            "{{ dispatch('model-only') }}\nSplit here.\n{{ dispatch('effort-only') }}\n\
             Split here.\n{{ dispatch('both-pins') }}\n",
        );
        fixture
    }

    fn conditional_dependency_fixture() -> CollectionFixture {
        let fixture = CollectionFixture::new();
        fixture.file(
            "plugins/alpha/plugin.yaml",
            "dependencies: [beta, unused]\nparameters: {deep: {type: string, default: alpha-default}}\n",
        );
        fixture.file(
            "plugins/beta/plugin.yaml",
            "parameters: {deep: {type: bool, default: false}}\n",
        );
        fixture.file(
            "plugins/unused/plugin.yaml",
            "parameters: {deep: {type: int, default: 0}}\n",
        );
        fixture.role("unused", "unused", "", "{{ undefined_in_unused_role }}");
        fixture.role(
            "beta",
            "reviewer",
            "targets: {codex: {model: default-model, model_reasoning_effort: low, when: {deep: {model: 'flag`model', model_reasoning_effort: high}}}}\n",
            "Source selection: {{ params.deep }}.\n",
        );
        fixture.skill("{{ dispatch('reviewer') }}\n");
        fixture
    }

    #[test]
    fn dependency_dispatch_resolves_explicit_pins_like_independent_source_selection() {
        let fixture = conditional_dependency_fixture();
        let project = fixture.load();
        let beneficiary = alpha(&project);
        let beta = project
            .units()
            .into_iter()
            .find(|unit| unit.plugin_name() == Some("beta"))
            .unwrap();
        let role = &beta.artifacts()[0];
        let host = package_codex();
        let overrides = [params::parse_override("deep=yes").unwrap()];

        for (flags, model, effort, deep) in [
            (&[][..], "default-model", "low", "False"),
            (&overrides[..], "flag`model", "high", "True"),
        ] {
            let caller_params = params::resolve(&beneficiary.info().parameters, flags).unwrap();
            let lookup = RoleLookup::new(beneficiary, &host, &caller_params, flags);
            assert!(
                lookup
                    .claims()
                    .iter()
                    .any(|claim| claim.owner == Some("unused"))
            );
            assert!(lookup.reached().is_empty());
            assert!(lookup.findings().is_empty());

            let rendered = compile::render_scoped(
                entry(beneficiary),
                &RenderCtx::for_unit(beneficiary, &host, &caller_params),
                &lookup,
            )
            .unwrap();
            let reached = lookup.reached();
            let [copy] = reached.as_slice() else {
                panic!("expected only the reached Beta role");
            };

            let source_params = params::resolve(&beta.info().parameters, flags).unwrap();
            let source_ctx = RenderCtx::for_unit(beta, &host, &source_params);
            let view = select(role, host.id, &beta.info().parameters, &source_params).unwrap();
            assert_eq!(copy.body, compile::render(role, &source_ctx).unwrap());
            assert_eq!(copy.body, format!("Source selection: {deep}.\n"));
            for (key, pin, value) in [
                ("model", &copy.pins.model, model),
                ("model_reasoning_effort", &copy.pins.effort, effort),
            ] {
                let pin = pin.as_ref().unwrap();
                assert_eq!(pin.value, value);
                assert_eq!(pin.authored.path, view.leaf(key).unwrap().path);
                assert_eq!(pin.authored.value, view.leaf(key).unwrap().value);
            }
            assert_codex_dispatch(
                &rendered,
                LaunchRoute::ContainingSkill("reviewer"),
                Some(model),
                Some(effort),
            );
            assert!(lookup.findings().is_empty());
        }
    }

    #[test]
    fn pin_findings_survive_missing_later_dispatch() {
        assert_pin_finding_after_failed_render(
            "{{ dispatch('completed') }}{{ dispatch('unknown-later') }}",
            "completed",
            "unknown role \"unknown-later\"",
        );
    }

    #[test]
    fn pin_findings_survive_reached_body_failure() {
        assert_pin_finding_after_failed_render(
            "{{ dispatch('broken') }}",
            "broken",
            "missing-role-fragment.j2",
        );
    }

    #[test]
    fn rejected_source_parameter_retains_only_independent_pin_finding() {
        let fixture = conditional_dependency_fixture();
        fixture.role(
            "beta",
            "reviewer",
            "targets: {codex: {model: ' rejected-model ', model_reasoning_effort: rejected-effort, when: {deep: {model_reasoning_effort: high}}}}\n",
            "{{ unevaluated_prompt }}",
        );
        let project = fixture.load();
        let unit = alpha(&project);
        let host = package_codex();
        let flags = [params::parse_override("deep=alpha-selected").unwrap()];
        let params = params::resolve(&unit.info().parameters, &flags).unwrap();
        let ctx = RenderCtx::for_unit(unit, &host, &params);
        let lookup = RoleLookup::new(unit, &host, &params, &flags);
        let claims = lookup.claims();
        assert!(claims.iter().any(|role| role.name == "reviewer"));
        assert!(lookup.reached().is_empty());
        assert!(lookup.findings().is_empty());

        for _ in 0..2 {
            let error = compile::render_scoped(entry(unit), &ctx, &lookup).unwrap_err();
            let message = describe_dispatch_error(&error);
            for detail in [
                "parameters for beta:reviewer",
                "deep",
                "bool",
                "alpha-selected",
            ] {
                assert!(message.contains(detail), "{message}");
            }
            assert!(!message.contains("unevaluated_prompt"), "{message}");
            assert!(lookup.reached().is_empty());
            assert_eq!(lookup.claims(), claims);
            assert_beta_model_finding(&lookup, "reviewer");
        }
    }

    #[test]
    fn rejected_source_parameter_retains_model_finding_with_conflicting_effort() {
        let fixture = conditional_dependency_fixture();
        fixture.file(
            "plugins/beta/plugin.yaml",
            "parameters:\n  deep: {type: bool, default: false}\n  first: {type: bool, default: true}\n  second: {type: bool, default: false}\n",
        );
        fixture.role("alpha", "completed", "", "Renderable prompt.\n");
        fixture.skill("{{ dispatch('completed') }}{{ dispatch('reviewer') }}");
        fixture.role(
            "beta",
            "reviewer",
            "targets:\n  codex:\n    model: ' rejected-model '\n    when:\n      first: {model_reasoning_effort: low}\n      second: {model_reasoning_effort: rejected-effort}\n",
            "{{ unevaluated_prompt }}",
        );
        let project = fixture.load();
        let unit = alpha(&project);
        let host = package_codex();

        for second in ["second=false", "second=true"] {
            let flags = [
                params::parse_override("deep=alpha-selected").unwrap(),
                params::parse_override(second).unwrap(),
            ];
            let params = params::resolve(&unit.info().parameters, &flags).unwrap();
            let ctx = RenderCtx::for_unit(unit, &host, &params);
            let lookup = RoleLookup::new(unit, &host, &params, &flags);

            let error = compile::render_scoped(entry(unit), &ctx, &lookup).unwrap_err();
            let message = describe_dispatch_error(&error);
            for detail in [
                "parameters for beta:reviewer",
                "deep",
                "bool",
                "alpha-selected",
            ] {
                assert!(message.contains(detail), "{second}: {message}");
            }
            assert!(
                !message.contains("unevaluated_prompt"),
                "{second}: {message}"
            );
            assert!(
                lookup.reached().is_empty(),
                "{second}: failed render must withhold even the completed role"
            );
            assert_beta_model_finding(&lookup, "reviewer");
        }
    }

    fn assert_pin_finding_after_failed_render(calls: &str, role: &str, reason: &str) {
        let fixture = CollectionFixture::new();
        fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
        fixture.role(
            "beta",
            "completed",
            "targets: {codex: {model: ' rejected-model '}}\n",
            "Renderable prompt.\n",
        );
        fixture.role(
            "beta",
            "broken",
            "targets: {codex: {model: ' rejected-model '}}\n",
            "{% include 'missing-role-fragment.j2' %}\n",
        );
        fixture.skill(calls);
        let project = fixture.load();
        let unit = alpha(&project);
        let host = package_codex();
        let params = defaults(&project);
        let lookup = RoleLookup::new(unit, &host, &params, &[]);
        let ctx = RenderCtx::for_unit(unit, &host, &params);
        assert!(lookup.findings().is_empty());
        for _ in 0..2 {
            let error = compile::render_scoped(entry(unit), &ctx, &lookup).unwrap_err();
            let error = describe_dispatch_error(&error);
            assert!(error.contains(reason), "{error}");
            assert!(
                lookup.reached().is_empty(),
                "failed render must withhold role copies"
            );
            assert_beta_model_finding(&lookup, role);
        }
    }

    #[test]
    fn package_dispatch_propagates_independent_effective_pins_with_authored_paths() {
        let fixture = independent_pins_fixture();
        let project = fixture.load();
        let unit = alpha(&project);
        let host = package_codex();
        let params = defaults(&project);
        let ctx = RenderCtx::for_unit(unit, &host, &params);
        let lookup = RoleLookup::new(unit, &host, &params, &[]);
        let rendered = compile::render_scoped(entry(unit), &ctx, &lookup).unwrap();
        let reached = lookup.reached();
        let launches: Vec<_> = rendered.split("Split here.").collect();
        let expected = [
            ("model-only", Some("gpt-6.2-sol"), None),
            ("effort-only", None, Some("xhigh")),
            ("both-pins", Some("fixture-review-model"), Some("medium")),
        ];
        assert_eq!(reached.len(), expected.len());
        assert_eq!(launches.len(), expected.len(), "{rendered}");
        for ((copy, instructions), (role, model, effort)) in
            reached.iter().zip(launches).zip(expected)
        {
            assert_eq!(copy.identity.name, role);
            assert_eq!(copy.identity.owner, Some("beta"));
            assert_eq!(
                copy.identity.source_path,
                fixture
                    .0
                    .path()
                    .join(format!("plugins/beta/agents/{role}.md"))
            );
            for (pin, expected, path) in [
                (&copy.pins.model, model, "targets.codex.model"),
                (
                    &copy.pins.effort,
                    effort,
                    "targets.codex.when.deep.model_reasoning_effort",
                ),
            ] {
                assert_eq!(pin.as_ref().map(|pin| pin.value.as_str()), expected);
                if let Some(pin) = pin {
                    assert_eq!(pin.authored.path, path);
                    assert_eq!(pin.authored.value.as_str(), expected);
                }
            }
            assert_codex_dispatch(
                instructions,
                LaunchRoute::ContainingSkill(role),
                model,
                effort,
            );
        }
    }

    #[test]
    fn reached_dependency_retains_its_rejected_pin_finding_and_valid_effort() {
        let fixture = CollectionFixture::new();
        fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
        fixture.role(
            "beta",
            "reviewer",
            "targets: {codex: {model: ' rejected-model ', model_reasoning_effort: low}}\n",
            "Dependency prompt.\n",
        );
        fixture.skill(
            "{{ dispatch('beta:reviewer') }}\n\nSecond dispatch.\n\n{{ dispatch('beta:reviewer') }}\n",
        );
        let project = fixture.load();
        let unit = alpha(&project);
        let host = package_codex();
        let params = defaults(&project);
        let ctx = RenderCtx::for_unit(unit, &host, &params);
        let lookup = RoleLookup::new(unit, &host, &params, &[]);

        let rendered = compile::render_scoped(entry(unit), &ctx, &lookup).unwrap();
        let (first, second) = rendered.split_once("Second dispatch.").unwrap();
        for instructions in [first, second] {
            assert_codex_dispatch(
                instructions,
                LaunchRoute::ContainingSkill("reviewer"),
                None,
                Some("low"),
            );
        }
        assert!(!rendered.contains("rejected-model"), "{rendered}");
        let reached = lookup.reached();
        let [role] = reached.as_slice() else {
            panic!("repeated calls must reach a single source role");
        };
        assert_eq!(role.identity.owner, Some("beta"));
        assert_eq!(role.beneficiary, Some("alpha"));
        assert!(role.pins.model.is_none());
        assert_eq!(role.pins.effort.as_ref().unwrap().value, "low");

        assert_beta_model_finding(&lookup, "reviewer");
    }

    fn assert_beta_model_finding(lookup: &RoleLookup<'_>, role: &str) {
        let findings = lookup.findings();
        let [finding] = findings.as_slice() else {
            panic!("expected one evaluated pin finding for {role}, got {findings:?}");
        };
        assert_eq!(finding.beneficiary, Some("alpha"));
        let finding = &finding.diagnostic;
        assert_eq!(finding.rule(), &WLC017);
        assert_eq!(finding.host.as_deref(), Some("codex"));
        assert_eq!(finding.plugin.as_deref(), Some("beta"));
        assert_eq!(finding.artifact.as_ref().unwrap().name, role);
        let source = finding.location.as_ref().unwrap().replace('\\', "/");
        assert_eq!(source, format!("plugins/beta/agents/{role}.md"));
        assert!(finding.message.contains("targets.codex.model"));
        assert!(finding.message.contains(" rejected-model "));
    }

    fn scoped_markdown_fixture() -> CollectionFixture {
        let fixture = CollectionFixture::new();
        fixture.skill("Primary skill.\n");
        fixture.role(
            "alpha",
            "reviewer",
            "targets: {codex: {model: fixture-review-model, model_reasoning_effort: high}}\n",
            "Review prompt.\n",
        );
        fixture.file(
            "plugins/alpha/skills/entry/local.j2",
            "Companion loader root.\n",
        );
        fixture.file("plugins/alpha/local.j2", "Plugin Markdown loader root.\n");
        fixture.file(
            "plugins/alpha/skills/entry/references/step.md",
            "{{ skill.name }}\n{% include 'local.j2' %}\n\
             {{ ask('Companion question?') }}\n{{ dispatch('reviewer') }}\n",
        );
        fixture.file(
            "plugins/alpha/shared/procedure.md",
            "{%- from 'weaft/ask.j2' import ask -%}\n\
             {{ plugin.name }}\n{% include 'local.j2' %}\n\
             {{ ask('Plugin question?') }}\n{{ dispatch('reviewer') }}\n",
        );
        fixture.file(
            "plugins/alpha/shared/no-import.md",
            "{{ ask('No implicit plugin import?') }}\n",
        );
        fixture
    }

    #[test]
    fn markdown_guards_cannot_dispatch_roles_or_evaluate_prompts() {
        let fixture = CollectionFixture::new();
        fixture.skill("Primary skill.\n");
        fixture.role(
            "alpha",
            "guard-role",
            "targets: {codex: {model: ' rejected-model '}}\n",
            "Guard prompt.\n",
        );
        fixture.role("alpha", "broken-role", "", "{{ unevaluated_prompt }}");
        fixture.file(
            "plugins/alpha/plugin.yaml",
            "parameters: {show: {type: bool, default: false}}\n",
        );
        let host = package_codex();
        for (guard, omitted) in [
            ("host.id == 'codex' and params.show", true),
            (
                "weaft_codex_dispatch is defined and weaft_codex_dispatch('guard-role') is none",
                true,
            ),
            ("weaft_codex_dispatch('broken-role') is none", false),
        ] {
            let source = format!("---\nwhen: {guard}\n---\n{{{{ dispatch('broken-role') }}}}\n");
            fixture.file("plugins/alpha/skills/entry/references/guard.md", &source);
            fixture.file("plugins/alpha/shared/guard.md", &source);
            let project = fixture.load();
            let unit = alpha(&project);
            let params = params::resolve(&unit.info().parameters, &[]).unwrap();
            let ctx = RenderCtx::for_unit(unit, &host, &params);
            let lookup = RoleLookup::new(unit, &host, &params, &[]);
            let owner = entry(unit);
            let companions = companions::discover(owner, unit).unwrap();
            let (_, companion) = companions.variants.select(host.id).next().unwrap();
            let plugin_files = &unit.plugin.unwrap().root_files.files;
            let (_, plugin_file) = plugin_files.select(host.id).next().unwrap();
            for result in [
                compile::render_companion_scoped(owner, companion.unwrap(), &ctx, &lookup),
                compile::render_plugin_markdown_scoped(plugin_file.unwrap(), &ctx, &lookup),
            ] {
                if omitted {
                    assert!(
                        matches!(result.unwrap(), CompanionRender::Omitted { when } if when == guard)
                    );
                } else {
                    let message = describe_dispatch_error(&result.unwrap_err());
                    assert!(
                        message.contains("weaft_codex_dispatch is unknown"),
                        "{message}"
                    );
                    assert!(!message.contains("unevaluated_prompt"), "{message}");
                }
            }
            assert!(lookup.reached().is_empty(), "{guard}");
            assert!(lookup.findings().is_empty(), "{guard}");
        }
    }

    #[test]
    fn companion_and_plugin_markdown_share_dispatch_without_losing_local_context() {
        let fixture = scoped_markdown_fixture();
        let project = fixture.load();
        let unit = alpha(&project);
        let host = package_codex();
        let params = defaults(&project);
        let ctx = RenderCtx::for_unit(unit, &host, &params);
        let plugin_files = &unit.plugin.unwrap().root_files.files;
        let get_plugin_markdown = |name| {
            plugin_files
                .select(host.id)
                .find(|(path, _)| *path == Path::new(name))
                .and_then(|(_, file)| file)
                .unwrap()
        };
        let plugin_lookup = RoleLookup::new(unit, &host, &params, &[]);
        let rendered = markdown(
            compile::render_plugin_markdown_scoped(
                get_plugin_markdown("shared/procedure.md"),
                &ctx,
                &plugin_lookup,
            )
            .unwrap(),
        );
        let launch = rendered
            .strip_prefix(
                "alpha\nPlugin Markdown loader root.\n\n\
                 Ask the user before crossing the sandbox boundary; Codex gates approvals itself. \
                 Ask the user: \"Plugin question?\".\n",
            )
            .unwrap_or_else(|| panic!("wrong plugin Markdown content: {rendered}"));
        assert_codex_dispatch(
            launch,
            LaunchRoute::Handoff("reviewer"),
            Some("fixture-review-model"),
            Some("high"),
        );
        assert_eq!(plugin_lookup.reached().len(), 1);
        assert_eq!(plugin_lookup.reached()[0].identity.name, "reviewer");

        let error = compile::render_plugin_markdown_scoped(
            get_plugin_markdown("shared/no-import.md"),
            &ctx,
            &plugin_lookup,
        )
        .expect_err("plugin Markdown still requires an explicit ask import");
        let message = describe_dispatch_error(&error).replace('\\', "/");
        for detail in ["shared/no-import.md", "ask", "explicit import"] {
            assert!(message.contains(detail), "{message}");
        }
        assert_scoped_companion_dispatch(unit, &ctx);
    }

    fn assert_scoped_companion_dispatch(unit: Unit<'_>, ctx: &RenderCtx<'_>) {
        let owner = entry(unit);
        let companion_lookup = RoleLookup::new(unit, ctx.host, ctx.params, &[]);

        let discovery = companions::discover(owner, unit).unwrap();
        let (_, companion) = discovery
            .variants
            .select(ctx.host.id)
            .find(|(path, _)| *path == Path::new("references/step.md"))
            .unwrap();
        let rendered = markdown(
            compile::render_companion_scoped(owner, companion.unwrap(), ctx, &companion_lookup)
                .unwrap(),
        );
        let launch = rendered
            .strip_prefix(
                "entry\nCompanion loader root.\n\n\
                 Ask the user before crossing the sandbox boundary; Codex gates approvals itself. \
                 Ask the user: \"Companion question?\".\n",
            )
            .unwrap_or_else(|| panic!("wrong companion content: {rendered}"));
        assert_codex_dispatch(
            launch,
            LaunchRoute::ContainingSkill("reviewer"),
            Some("fixture-review-model"),
            Some("high"),
        );
        assert_eq!(companion_lookup.reached().len(), 1);
        assert_eq!(companion_lookup.reached()[0].identity.name, "reviewer");
    }

    #[test]
    fn native_dispatch_keeps_host_tools_and_unsupported_dispatch_keeps_drop_diagnostic() {
        let (_scratch, project) = newline_fixture(
            "{{ dispatch('reviewer') }}\n",
            &[(
                "agents/reviewer.md",
                "---\nname: reviewer\ndescription: Test role.\n---\nReview prompt.\n",
            )],
        );
        let unit = project.units()[0];
        let params = defaults(&project);
        let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");

        for (host, expected) in [
            (
                &capability::CLAUDE_CODE,
                "Use `Task` to delegate the task to the `reviewer` subagent.",
            ),
            (
                &capability::ANTIGRAVITY,
                "Use `invoke_subagent` to delegate the task to the `reviewer` subagent.",
            ),
        ] {
            let ctx = RenderCtx::for_unit(unit, host, &params);
            let lookup = RoleLookup::new(unit, host, &params, &[]);
            let rendered = compile::render_scoped(skill, &ctx, &lookup).unwrap();
            assert_eq!(rendered.trim_end_matches('\n'), expected);
        }

        let ctx = RenderCtx::for_unit(unit, &AGENTS_MD, &params);
        let lookup = RoleLookup::new(unit, &AGENTS_MD, &params, &[]);
        let rendered = compile::render_scoped(skill, &ctx, &lookup).unwrap();
        assert!(
            rendered.to_lowercase().contains("unavailable"),
            "{rendered}"
        );
        assert!(
            weaft_core::lint::run(&project, false, &|_| true)
                .iter()
                .any(|diag| diag.rule() == &WLC001
                    && diag.message.contains(AGENTS_MD.id)
                    && diag
                        .artifact
                        .as_ref()
                        .is_some_and(|artifact| artifact.name == "reviewer"))
        );
    }

    #[test]
    fn targets_plugin_scope_legend_names_reference_file_disposition() {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_weaft"))
            .arg("targets")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "weaft targets failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let legend = stdout
            .lines()
            .find_map(|line| {
                line.strip_prefix("plugin-scope disposition (")
                    .and_then(|line| line.strip_suffix("):"))
            })
            .expect("weaft targets must print the plugin-scope disposition legend");
        assert!(
            legend
                .split(" / ")
                .any(|label| label == "fold→reference-file"),
            "{legend}"
        );
    }
}
