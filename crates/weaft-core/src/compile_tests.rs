use super::*;
use crate::ir::{ArtifactMeta, Targets};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::capability::{AGENTS_MD, CLAUDE_CODE, CURSOR, OPENCODE};

pub(super) fn fixture(
    kind: ArtifactKind,
    name: &str,
    body: &str,
    source_path: impl Into<PathBuf>,
) -> Artifact {
    Artifact {
        kind,
        frontmatter: ArtifactMeta {
            name: name.into(),
            description: "d".into(),
            targets: Targets::default(),
            kind_override: None,
            when: None,
            fields: BTreeMap::new(),
        },
        body: body.into(),
        source_path: source_path.into(),
    }
}

fn skill(body: &str) -> Artifact {
    fixture(ArtifactKind::Skill, "demo", body, "demo.md")
}

fn project() -> ProjectInfo {
    ProjectInfo {
        name: "proj".into(),
        version: "0.1.0".into(),
        description: String::new(),
        meta: Default::default(),
        targets: Targets::default(),
        parameters: BTreeMap::new(),
        model_profiles: BTreeMap::new(),
        template_imports: Vec::new(),
        shared_resources: Vec::new(),
        settings: None,
        mcp_servers: BTreeMap::new(),
        ignore: Vec::new(),
        plugin: None,
        lint: None,
        plugins_dir: None,
        marketplace: None,
    }
}

#[test]
fn reference_role_selects_authored_local_containment() {
    let info = project();
    let params = ParamValues::default();
    let mut ctx = flat_ctx(
        &info,
        &weaft_hosts::capability::CODEX,
        &params,
        Path::new("collection"),
    );
    assert_eq!(agent_local_containment(&ctx), None);
    ctx.source_dir = Path::new("collection/plugins/author");
    ctx.plugin = Some(PluginView {
        name: "author",
        description: "",
        version: None,
    });
    assert_eq!(agent_local_containment(&ctx), Some(ctx.source_dir));
    ctx.host = &CLAUDE_CODE;
    assert_eq!(agent_local_containment(&ctx), None);
}

#[test]
fn project_info_template_context_ignores_new_keys() {
    let body = "{{ project }}";
    let plain = render(
        &skill(body),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    let with_keys = ProjectInfo {
        plugins_dir: Some(yaml_serde::Value::String("plugins".into())),
        marketplace: Some(yaml_serde::from_str("{name: m, owner: {name: o}}").unwrap()),
        ..project()
    };
    let keyed = render(
        &skill(body),
        &flat_ctx(&with_keys, &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert_eq!(plain, keyed);
}

#[test]
fn renders_skill_name_and_host() {
    let s = skill("# {{ skill.name }} on {{ host.display_name }}");
    let out = render(
        &s,
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert_eq!(out, "# demo on Claude Code");
}

#[test]
fn host_branch_differs_per_target() {
    let body = "{% if host.permission_model == \"explicit\" %}ASK{% else %}GATE{% endif %}";
    let claude = render(
        &skill(body),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    let cursor = render(
        &skill(body),
        &flat_ctx(&project(), &CURSOR, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert_eq!(claude, "ASK");
    assert_eq!(cursor, "GATE");
}

/// Every expected line is the v0.1.0 binary's output for the same template.
#[test]
fn printed_values_keep_lowercase_literals() {
    for (body, expected) in [
        ("{{ true }} {{ false }} {{ none }}", "true false none"),
        ("{{ 1 == 1 }} {{ 1 in [2] }}", "true false"),
        (
            r#"{{ [true, none, "a", 1.0, 2] }}"#,
            r#"[true, none, "a", 1.0, 2]"#,
        ),
        (
            r#"{{ {"k": true, "n": {"x": none}} }}"#,
            r#"{"k": true, "n": {"x": none}}"#,
        ),
        (
            "{{ [[true], (none,)] }} {{ {true: 1} }}",
            "[[true], [none]] {true: 1}",
        ),
        ("{{ [] }} {{ {} }} {{ range(3) }}", "[] {} [0, 1, 2]"),
        (r#"{{ ["a\"b\nc'"] }}"#, r#"["a\"b\nc'"]"#),
        ("{{ [true] | reverse }}", "[true]"),
        ("{% set y %}{{ true }}{% endset %}{{ y ~ '!' }}", "true!"),
        ("{{ 'True' }} {{ ['None'] }}", r#"True ["None"]"#),
    ] {
        let rendered = render(
            &skill(body),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert_eq!(rendered, expected, "{body}");
    }
}

#[test]
fn undefined_capability_is_error() {
    let err = render(
        &skill("{{ host.nonexistent_field }}"),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap_err();
    let WeftError::Render { source, .. } = err else {
        panic!("expected a render error, got {err:?}");
    };
    assert_eq!(source.kind(), ErrorKind::UndefinedError);
    assert_eq!(source.to_string(), "undefined value (in <string>:2)");
}

fn agent(body: &str) -> Artifact {
    fixture(ArtifactKind::Subagent, "demo-agent", body, "demo-agent.md")
}

const ASK_BODY: &str = "{{ ask(\"Pick one\", options=[\"a\", \"b\"]) }}";

#[test]
fn ask_macro_emits_structured_tool_for_claude_skill() {
    let out = render(
        &skill(ASK_BODY),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert!(out.contains("AskUserQuestion"), "got: {out}");
    assert!(out.contains("Pick one"));
    assert!(out.contains("options: a, b"));
}

#[test]
fn ask_macro_uses_non_blocking_phrasing_for_cursor() {
    let out = render(
        &skill(ASK_BODY),
        &flat_ctx(&project(), &CURSOR, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert!(!out.contains("AskUserQuestion"));
    assert!(out.contains("ask question tool"));
    assert!(out.contains("keep working"));
}

#[test]
fn ask_macro_falls_back_to_prose_for_agents_md() {
    let out = render(
        &skill(ASK_BODY),
        &flat_ctx(&project(), &AGENTS_MD, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert!(!out.contains("AskUserQuestion"));
    // agents-md has no question primitive → uses the prose fallback verbatim.
    assert!(
        out.contains("Ask the user explicitly before any destructive action."),
        "got: {out}"
    );
}

#[test]
fn ask_macro_never_names_the_question_tool_in_a_claude_subagent() {
    // Claude's AskUserQuestion is unavailable to subagents: the macro degrades both when
    // flagged `subagent=true` and, via the shared render context, when unflagged.
    for (case, body) in [
        ("flagged", "{{ ask(\"Pick one\", subagent=true) }}"),
        ("autodetected", "{{ ask(\"Pick one\") }}"),
    ] {
        let out = render(
            &agent(body),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(!out.contains("AskUserQuestion"), "{case}: {out}");
        assert!(out.contains("Pick one"), "{case}: {out}");
    }
}

/// Render a subagent body on `host` with the shared fixtures.
fn render_agent_on(body: &str, host: &HostCapabilities) -> Result<String, WeftError> {
    render(
        &agent(body),
        &flat_ctx(&project(), host, &BTreeMap::new(), Path::new(".")),
    )
}

#[test]
fn plugin_markdown_unknown_function_keeps_template_location() {
    let tree = crate::test_support::Tree::new("plugin-markdown-location", "");
    let loaded = tree.load().unwrap();
    let params = ParamValues::new();
    let ctx = RenderCtx::for_unit(loaded.units()[0], &CLAUDE_CODE, &params);
    let path = loaded.root.join("guide.md");
    let file = CompanionFile {
        authored: path.clone(),
        target: path.clone(),
    };
    std::fs::write(&path, "First line.\n{{ misspelled() }}\n").unwrap();
    let Err(WeftError::Render { source, .. }) = render_plugin_markdown(&file, &ctx) else {
        panic!("expected a template render error");
    };
    assert_eq!(source.kind(), ErrorKind::UnknownFunction);
    assert_eq!(source.line(), Some(2));
    assert!(source.detail().unwrap().contains("misspelled"));
}

#[test]
fn top_level_flag_rules_serialize_their_key_and_emitted_name_into_field_map() {
    // ADR-0015 M-a keeps the flag rule as data a template can read; pin the serde shape
    // `canonical.top_level_flag.key` rather than only the emitted names.
    let body = "{% for rule in host.kind.field_map %}\
        {% if rule.canonical.top_level_flag is defined %}\
        {{ rule.canonical.top_level_flag.key }}={{ rule.emitted }};\
        {% endif %}{% endfor %}";
    let out = render_agent_on(body, &CLAUDE_CODE).unwrap();
    assert_eq!(out, "readonly=disallowedTools;is_background=background;");
}

#[test]
fn omitted_on_purpose_is_invisible_to_templates() {
    // The opencode subagent cell is the one with a non-empty list, so a leak would show
    // here; the sibling `disposition` render proves `host.kind` itself resolves.
    assert_eq!(
        render_agent_on("{{ host.kind.disposition }}", &OPENCODE).unwrap(),
        "native",
    );
    assert!(
        render_agent_on("{{ host.kind.omitted_on_purpose }}", &OPENCODE).is_err(),
        "omitted_on_purpose is serde-skipped, so strict undefined must reject it",
    );
}

#[test]
fn ask_macro_double_import_coexists() {
    // A skill body that already carries the explicit import must render correctly even though
    // the compiler also auto-prepends it. minijinja must tolerate the duplicate.
    let body = "{% from \"weaft/ask.j2\" import ask %}\n{{ ask(\"Pick one\") }}";
    let out = render(
        &skill(body),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert!(out.contains("AskUserQuestion"), "got: {out}");
    assert!(out.contains("Pick one"));
}

mod companion_contract {
    use super::super::{
        Artifact, CompanionRender, HostCapabilities, RenderCtx, WeftError, render, render_companion,
    };
    use crate::companions::discover;
    use crate::params::ParamValues;
    use crate::test_support::Tree;
    use minijinja::ErrorKind;
    use std::error::Error;
    use std::fmt::Write as _;
    use weaft_hosts::capability::{CLAUDE_CODE, CODEX, known_ids};

    const ANNOTATED: &str = concat!(
        "---\nwhen: params.unavailable\n---\n",
        "{% macro marker() %}macro reached{% endmacro %}\n",
        "{% block content %}base reached{% endblock %}\n",
    );

    fn render_loaded(
        tag: &str,
        body: &str,
        target: &str,
        host: &HostCapabilities,
    ) -> Result<String, WeftError> {
        let tree = Tree::new(tag, "");
        tree.file(
            "skills/translate/SKILL.md",
            &format!("---\nname: translate\ndescription: Translate.\n---\n{body}"),
        )
        .file("skills/translate/phases/annotated.md", target);
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner: &Artifact = unit.skills().next().unwrap();
        render(owner, &RenderCtx::for_unit(unit, host, &ParamValues::new()))
    }

    #[test]
    fn public_render_rejects_directory_skill_variant() {
        let tree = Tree::new("public-render-variant", "");
        tree.file(
            "skills/translate/SKILL.md",
            "---\nname: translate\ndescription: Translate.\n---\n{% include 'run##codex.sh' %}",
        )
        .file("skills/translate/run##codex.sh", "Raw {{ host.id }}");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = unit.skills().next().unwrap();
        let params = ParamValues::new();
        let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
        let error = render(owner, &ctx).unwrap_err();
        assert!(super::super::is_raw_variant_include(&error), "{error}");
    }

    fn error_chain(error: &dyn Error) -> String {
        let mut message = error.to_string();
        let mut cause = error.source();
        while let Some(error) = cause {
            write!(message, "\n{error}").expect("writing to a String cannot fail");
            cause = error.source();
        }
        message
    }

    #[test]
    fn reached_literal_include_rejects_when_even_after_import_of_same_template() {
        let error = render_loaded(
            "companion-literal-reached-after-import",
            concat!(
                "{% import 'phases/annotated.md' as a %}",
                "{{ a.marker() }}",
                "{% include 'phases/annotated.md' %}",
            ),
            ANNOTATED,
            &CODEX,
        )
        .unwrap_err();
        assert!(matches!(&error, WeftError::Render { .. }));
        let message = error_chain(&error);
        assert!(message.contains("phases/annotated.md"), "{message}");
        assert!(message.contains("when"), "{message}");
        assert!(message.contains("{% if"), "{message}");
    }

    #[test]
    fn reached_dynamic_include_rejects_when_and_names_caller_guard() {
        let error = render_loaded(
            "companion-dynamic-reached",
            "{% set target = 'phases/annotated.md' %}{% include target %}",
            ANNOTATED,
            &CLAUDE_CODE,
        )
        .unwrap_err();
        assert!(matches!(&error, WeftError::Render { .. }));
        let message = error_chain(&error);
        assert!(message.contains("phases/annotated.md"), "{message}");
        assert!(message.contains("when"), "{message}");
        assert!(message.contains("{% if"), "{message}");
    }

    #[test]
    fn include_guards_numeric_operands_adjacent_to_modifiers() {
        let body = "{% include 'phases/annotated.md' if true else 1ignore missing %}";
        assert_eq!(
            render_loaded(
                "companion-adjacent-numeric-ordinary",
                body,
                "Ordinary",
                &CODEX
            )
            .unwrap(),
            "Ordinary"
        );
        let error = render_loaded(
            "companion-adjacent-numeric-annotated",
            body,
            ANNOTATED,
            &CODEX,
        )
        .unwrap_err();
        let message = error_chain(&error);
        assert!(message.contains("phases/annotated.md"), "{message}");
        assert!(message.contains("{% if"), "{message}");
        assert_eq!(
            render_loaded(
                "companion-adjacent-numeric-missing",
                "{% include 'missing' ~ 1ignore missing %}",
                ANNOTATED,
                &CODEX,
            )
            .unwrap(),
            ""
        );
    }

    #[test]
    fn include_leaves_modifiers_embedded_in_identifiers_invalid() {
        for body in [
            "{% include phase1ignore missing %}",
            "{% include phase1with context %}",
        ] {
            let Err(WeftError::Render { source, .. }) =
                render_loaded("companion-adjacent-identifier-invalid", body, "", &CODEX)
            else {
                panic!("expected a syntax error for {body}");
            };
            assert_eq!(source.kind(), ErrorKind::SyntaxError, "{source}");
        }
    }

    #[test]
    fn dead_include_stays_unloaded_but_executed_import_from_and_extends_work() {
        for (tag, body, expected) in [
            (
                "companion-annotated-import",
                concat!(
                    "{% if false %}{% include 'phases/annotated.md' %}{% endif %}",
                    "{% import 'phases/annotated.md' as a %}{{ a.marker() }}\n",
                ),
                "macro reached\n",
            ),
            (
                "companion-annotated-from",
                "{% from 'phases/annotated.md' import marker %}{{ marker() }}\n",
                "macro reached\n",
            ),
            (
                "companion-annotated-extends",
                concat!(
                    "{% extends 'phases/annotated.md' %}",
                    "{% block content %}child reached{% endblock %}",
                ),
                "---\nwhen: params.unavailable\n---\n\nchild reached\n",
            ),
        ] {
            assert_eq!(
                render_loaded(tag, body, ANNOTATED, &CODEX).unwrap(),
                expected
            );
        }

        let malformed = "{% broken";
        assert_eq!(
            render_loaded(
                "companion-unloaded-malformed",
                "start{% if false %}{% include 'phases/annotated.md' %}{% endif %}\n",
                malformed,
                &CODEX,
            )
            .unwrap(),
            "start\n"
        );
    }

    #[test]
    fn ordinary_includes_keep_yaml_and_prose_fences() {
        for (tag, source, expected) in [
            (
                "companion-legacy-yaml",
                "---\nname: legacy\n---\nhello {{ host.id }}\n",
                "---\nname: legacy\n---\nhello codex\n",
            ),
            (
                "companion-legacy-prose",
                "---\nwhen: a prose line with no closing fence\n{{ host.id }}\n",
                "---\nwhen: a prose line with no closing fence\ncodex\n",
            ),
        ] {
            let body = "{% include 'phases/annotated.md' %}";
            assert_eq!(render_loaded(tag, body, source, &CODEX).unwrap(), expected);
        }
    }

    #[test]
    fn companion_and_reached_templates_use_lf_before_capture() {
        let tree = Tree::collection("companion-crlf-capture", "");
        tree.prose("plugins/alpha/skills/translate/SKILL.md")
            .file(
                "plugins/alpha/skills/translate/reference.md",
                concat!(
                    "---\r\nwhen: 'true'\r\n---\r\n\r\n",
                    "{% set phase %}{% include\r\n'phases/step.md' %}{% endset %}",
                    "{{ phase | length }}\r\n",
                ),
            )
            .file(
                "plugins/alpha/skills/translate/phases/step.md",
                "Phase\r\n{% include 'fragments/tail.md' %}",
            )
            .file("fragments/tail.md", "Tail\r\n");
        let project = tree.load().unwrap();
        let unit = project.units()[1];
        let owner = unit.skills().next().unwrap();
        let discovery = discover(owner, unit).unwrap();
        let candidate = discovery
            .variants
            .select(CODEX.id)
            .find(|(path, _)| *path == std::path::Path::new("reference.md"))
            .and_then(|(_, file)| file)
            .unwrap();
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        let CompanionRender::Emitted { bytes, .. } =
            render_companion(owner, candidate, &context).unwrap()
        else {
            panic!("the true companion should render");
        };
        assert_eq!(bytes, b"\n11\n");
    }

    #[test]
    fn host_is_in_body_matches_any_host_and_validates_all_arguments() {
        let body = r#"{{ host_is("claude-code", "codex") }}/{{ host_is("claude-code") }}"#;
        assert_eq!(
            render_loaded("companion-host-is-body", body, "", &CODEX).unwrap(),
            "true/false"
        );

        let body = r#"{{ host_is("codex", "codx") }}"#;
        let error = render_loaded("companion-host-is-unknown", body, "", &CODEX).unwrap_err();
        let message = error_chain(&error);
        assert!(message.contains("codx"), "{message}");
        for id in known_ids() {
            assert!(message.contains(id), "missing {id} in {message}");
        }
    }

    #[test]
    fn ordinary_missing_include_retains_artifact_code_and_cause() {
        let error = render_loaded(
            "companion-ordinary-missing-include",
            "{% include 'references/missing-pattern.md' %}",
            "",
            &CLAUDE_CODE,
        )
        .unwrap_err();
        assert_eq!(
            miette::Diagnostic::code(&error).unwrap().to_string(),
            "weaft::compile::render"
        );
        let WeftError::Render {
            artifact, source, ..
        } = error
        else {
            panic!("unexpected missing-include error: {error:?}");
        };
        assert_eq!(artifact, "translate");
        assert_eq!(source.kind(), ErrorKind::TemplateNotFound);
        assert!(source.to_string().contains("references/missing-pattern.md"));
    }
}

// BEGIN SGO-175 TEMPLATE IMPORTS TESTS
#[test]
fn project_view_omits_template_imports() {
    let info: ProjectInfo = yaml_serde::from_str(
        "name: proj\nversion: 0.1.0\ntemplate_imports:\n  - {from: fragments/a.j2, names: [helper]}\n",
    )
    .unwrap();
    // The manifest keeps the declaration; only the template view hides it.
    let manifest = yaml_serde::to_string(&info).unwrap();
    assert!(manifest.contains("template_imports"), "{manifest}");
    let view = project_view(&info);
    assert!(view.get_attr("template_imports").unwrap().is_undefined());
    assert_eq!(view.get_attr("name").unwrap().as_str(), Some("proj"));
}
// END SGO-175 TEMPLATE IMPORTS TESTS
