use crate::companions::discover;
use crate::diag::WeftError;
use crate::ir::Artifact;
use crate::params::ParamValues;
use crate::render::{CompanionRender, RenderCtx, is_raw_variant_include, render, render_companion};
use crate::test_support::Tree;
use minijinja::ErrorKind;
use std::error::Error;
use std::fmt::Write as _;
use weaft_hosts::capability::{CLAUDE_CODE, CODEX, HostCapabilities, known_ids};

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
    assert!(is_raw_variant_include(&error), "{error}");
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
