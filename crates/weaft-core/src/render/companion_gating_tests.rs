use crate::companions::fixtures::{
    assert_render_error, candidate, emitted, error_chain, owner, paths, tree,
};
use crate::companions::{CompanionFinding, discover};
use crate::diag::WeftError;
use crate::params::{ParamValues, resolve};
use crate::render::{CompanionRender, RenderCtx, render_companion};
use crate::test_support::Tree;
use minijinja::ErrorKind;
use std::path::Path;
use weaft_hosts::capability::{CLAUDE_CODE, CODEX, known_ids};

const MALFORMED_GATED_BODIES: &[(&str, &str)] = &[
    ("companion-false-malformed", "{% include 'leaf.md' %}\n{{"),
    (
        "companion-false-unmatched-quote",
        "{{ \"unfinished\n{# {% include 'example.md' %} #}\n{% include 'leaf.md' %}",
    ),
    (
        "companion-false-same-double-quote",
        "{{ \"unfinished\n{% include \"leaf.md\" %}",
    ),
    (
        "companion-false-same-single-quote",
        "{{ 'unfinished\n{% include 'leaf.md' %}",
    ),
    (
        "companion-false-quote-in-comment",
        "{{ \"unfinished\n{# \" {% include 'example.md' %} #}\n{% include 'leaf.md' %}",
    ),
    (
        "companion-false-quote-in-raw",
        "{{ \"unfinished\n{% raw %}\" {% include 'example.md' %}{% endraw %}\n{% include 'leaf.md' %}",
    ),
    (
        "companion-false-closed-string-before-error",
        "{% include 'leaf.md' %}\n{{ \"literal\n{% include 'example.md' %}\nstill literal\" + (",
    ),
    (
        "companion-false-independent-comment",
        "{{ \"literal {% include 'example.md' %} {#\" + (\n{% include 'leaf.md' %}\n{# author note #}",
    ),
    (
        "companion-false-independent-raw-block",
        "{{ \"literal {% include 'example.md' %} {% raw %}\" + (\n{% include 'leaf.md' %}\n{% raw %}author note{% endraw %}",
    ),
    (
        "companion-false-comment-marker-before-raw-block",
        "{{ \"literal {#\" + (\n{% include 'leaf.md' %}\n{% raw %} #} {% include 'example.md' %} {% endraw %}",
    ),
    (
        "companion-false-raw-opener-before-comment",
        "{{ \"literal {% raw %}\" + (\n{% include 'leaf.md' %}\n{# {% endraw %} {% include 'example.md' %} #}",
    ),
    (
        "companion-false-inline-raw-example-in-recovered-comment",
        "{{ \"unfinished\n{# \" {% raw %} {% include 'example.md' %} #}\n{% include 'leaf.md' %}\n{% endraw %}",
    ),
    (
        "companion-false-same-line-raw-example-in-recovered-comment",
        "{{ \"unfinished {# \" {% raw %} {% include 'example.md' %} #}\n{% include 'leaf.md' %}\n{% endraw %}",
    ),
    (
        "companion-false-complete-raw-example-in-recovered-comment",
        "{{ \"unfinished {# \" note {% raw %} {% include 'example.md' %} #} {% include 'leaf.md' %} {% endraw %}",
    ),
    (
        "companion-false-logical-word-in-recovered-comment",
        "{{ \"unfinished {# \" and then (see this) {% raw %} {% include 'example.md' %} #} {% include 'leaf.md' %} {% endraw %}",
    ),
    (
        "companion-false-parenthetical-prose-in-recovered-comment",
        "{{ \"unfinished {# \" and (see this) {% raw %} {% include 'example.md' %} #} {% include 'leaf.md' %} {% endraw %}",
    ),
    (
        "companion-false-recovery-resumes-at-comment",
        "{{ \"literal {% include 'example.md' %}\n{# \" author note\n{{ \"{#\" }} #}\n{% include 'leaf.md' %}",
    ),
];

#[test]
fn false_resolved_parameter_omits_even_a_malformed_body_and_retains_its_expression() {
    for &(tag, body) in MALFORMED_GATED_BODIES {
        assert_omitted_malformed_companion(tag, body);
    }
}

#[test]
fn malformed_companion_preserves_a_closed_comment_after_an_unfinished_expression() {
    assert_omitted_malformed_companion(
        "companion-false-unquoted-comment",
        "{{ (\n{# {% include 'example.md' %} #}\n{% include 'leaf.md' %}",
    );
}

#[test]
fn malformed_companion_preserves_an_independent_raw_block_on_the_same_line() {
    for (name, continuation) in [
        ("plus", "+ ("),
        ("and", "and ("),
        ("and-adjacent", "and("),
        ("equal", "== ("),
        ("not-equal", "!=("),
        ("greater-equal", ">= ("),
        ("in", "in ("),
    ] {
        let body = format!(
            "{{{{ \"literal {{#\" {continuation} {{% raw %}} #}} {{% include 'example.md' %}} {{% endraw %}}\n{{% include 'leaf.md' %}}"
        );
        assert_omitted_malformed_companion(&format!("companion-false-same-line-raw-{name}"), &body);
    }
}

fn assert_omitted_malformed_companion(tag: &str, body: &str) {
    let tree = tree(tag, "root");
    tree.file(
        "skills/translate/phases/gated.md",
        &format!("---\nwhen: params.flag\n---\n{body}"),
    )
    .file("skills/translate/leaf.md", "Source only")
    .file("skills/translate/example.md", "Standalone");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    assert_eq!(
        paths(&discovery),
        ["example.md", "phases/gated.md"],
        "{tag}"
    );
    let file = candidate(&discovery, "phases/gated.md");
    assert_eq!(
        file.source_path,
        Path::new("skills/translate/phases/gated.md")
    );
    let defaults = resolve(&unit.info().parameters, &[]).unwrap();
    let context = RenderCtx::for_unit(unit, &CODEX, &defaults);
    assert!(matches!(
        render_companion(owner, file, &context).unwrap(),
        CompanionRender::Omitted { when } if when == "params.flag"
    ));
    let overrides = [("flag".into(), "true".into())];
    let params = resolve(&unit.info().parameters, &overrides).unwrap();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    assert!(matches!(
        render_companion(owner, file, &context),
        Err(WeftError::Render { source, .. }) if source.kind() == ErrorKind::SyntaxError
    ));
}

#[test]
fn malformed_companion_recovers_includes_after_a_separate_closed_quote() {
    let tree = tree("companion-separate-interrupted-quote", "root");
    tree.file(
        "skills/translate/gated.md",
        concat!(
            "---\nwhen: params.flag\n---\n",
            "{{ \"literal {#\" + \"unfinished\n",
            "{% include \"first.md\" %}\n",
            "{% include 'second.md' %}\n",
            "{# {% include 'example.md' %} #}",
        ),
    )
    .file("skills/translate/first.md", "Source only")
    .file("skills/translate/second.md", "Source only")
    .file("skills/translate/example.md", "Standalone");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    assert_eq!(paths(&discovery), ["example.md", "gated.md"]);
    let file = candidate(&discovery, "gated.md");
    let defaults = resolve(&unit.info().parameters, &[]).unwrap();
    let context = RenderCtx::for_unit(unit, &CODEX, &defaults);
    assert!(matches!(
        render_companion(owner, file, &context).unwrap(),
        CompanionRender::Omitted { .. }
    ));
    let overrides = [("flag".into(), "true".into())];
    let params = resolve(&unit.info().parameters, &overrides).unwrap();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    assert!(matches!(
        render_companion(owner, file, &context),
        Err(WeftError::Render { source, .. }) if source.kind() == ErrorKind::SyntaxError
    ));
}

#[test]
fn strict_conditions_preserve_valid_short_circuit_and_undefined_membership_semantics() {
    let tree = tree("companion-strict-valid", "root");
    for (name, expression) in [
        ("membership", r#"host.id in [params.missing_host, "codex"]"#),
        ("short", "false and params.missing_host.member"),
        ("default", "params.missing_host | default(true)"),
        ("silent-typo", r#"host.id == "codx""#),
    ] {
        tree.file(
            &format!("skills/translate/{name}.md"),
            &format!("---\nwhen: {expression}\n---\n{name}\n"),
        );
    }
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let params = ParamValues::new();
    for (host, member) in [(&CODEX, true), (&CLAUDE_CODE, false)] {
        let context = RenderCtx::for_unit(unit, host, &params);
        assert!(matches!(
            render_companion(owner, candidate(&discovery, "short.md"), &context).unwrap(),
            CompanionRender::Omitted { .. }
        ));
        assert!(matches!(
            render_companion(owner, candidate(&discovery, "silent-typo.md"), &context).unwrap(),
            CompanionRender::Omitted { .. }
        ));
        let (bytes, findings) = emitted(
            render_companion(owner, candidate(&discovery, "default.md"), &context).unwrap(),
        );
        assert_eq!(bytes, b"default\n");
        assert!(findings.is_empty());
        let rendered =
            render_companion(owner, candidate(&discovery, "membership.md"), &context).unwrap();
        if member {
            let (bytes, findings) = emitted(rendered);
            assert_eq!(bytes, b"membership\n");
            assert!(findings.is_empty());
        } else {
            assert!(matches!(
                rendered,
                CompanionRender::Omitted { when }
                if when == r#"host.id in [params.missing_host, "codex"]"#
            ));
        }
    }
}

#[test]
fn condition_context_exposes_only_resolved_params_and_host_wide_facts() {
    let tree = Tree::collection("companion-condition-context", "");
    tree.prose("plugins/alpha/skills/translate/SKILL.md").file(
        "plugins/alpha/skills/translate/context.md",
        concat!(
            "---\nwhen: >-\n",
            "  host.id == 'codex' and host.display_name == 'OpenAI Codex'\n",
            "  and host.kind is undefined and host.supports is undefined\n",
            "  and project is undefined and skill is undefined and plugin is undefined\n",
            "---\ncorrect context\n",
        ),
    );
    let project = tree.load().unwrap();
    let unit = project.units()[1];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    let (bytes, findings) =
        emitted(render_companion(owner, candidate(&discovery, "context.md"), &context).unwrap());
    assert_eq!(bytes, b"correct context\n");
    assert!(findings.is_empty());
}

#[test]
fn undefined_non_boolean_and_misspelled_host_conditions_report_actionable_errors() {
    for (tag, expr, expected) in [
        (
            "companion-undefined-when",
            "params.missing_host",
            "undefined",
        ),
        ("companion-string-when", "params.mode", "type: bool"),
        ("companion-unknown-host-when", r#"host_is("codx")"#, "codx"),
    ] {
        let tree = tree(tag, "root");
        tree.file(
            "skills/translate/references/check.md",
            &format!("---\nwhen: {expr}\n---\nbody\n"),
        );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = resolve(&unit.info().parameters, &[("mode".into(), "true".into())]).unwrap();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        let Err(error) = render_companion(
            owner,
            candidate(&discovery, "references/check.md"),
            &context,
        ) else {
            panic!("condition {expr:?} unexpectedly succeeded");
        };
        let message = error_chain(&error);
        for part in ["translate/references/check.md", "codex", expected] {
            assert!(message.contains(part), "missing {part:?} in {message:?}");
        }
        if expected == "codx" {
            for id in known_ids() {
                assert!(message.contains(id), "missing known host {id} in {message}");
            }
        }
    }
}

#[test]
fn strict_condition_rejects_undefined_in_boolean_context() {
    let tree = tree("companion-strict-boolean", "root");
    tree.file(
        "skills/translate/strict.md",
        "---\nwhen: not params.missing_host\n---\nWould ship in a lenient environment\n",
    );
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    let Err(error) = render_companion(owner, candidate(&discovery, "strict.md"), &context) else {
        panic!("the condition accepted an undefined operand to not");
    };
    assert_render_error(
        error,
        "codex",
        "translate/strict.md",
        ErrorKind::UndefinedError,
    );
}

#[test]
fn authored_empty_and_rendered_blank_files_ship_but_only_the_latter_warns() {
    let tree = tree("companion-empty-render", "root");
    tree.file("skills/translate/references/blank.md", "")
        .file("skills/translate/references/ws.md", "\n")
        .file("skills/translate/data/__init__.py", "")
        .file(
            "skills/translate/references/forgotten.md",
            "{% if false %}text{% endif %}\n",
        );
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    for (path, expected) in [
        ("references/blank.md", b"".as_slice()),
        ("references/ws.md", b"\n"),
        ("data/__init__.py", b""),
    ] {
        let (bytes, findings) =
            emitted(render_companion(owner, candidate(&discovery, path), &context).unwrap());
        assert_eq!(bytes, expected, "{path}");
        assert!(findings.is_empty(), "{findings:?}");
    }
    let path = "references/forgotten.md";
    let (bytes, findings) =
        emitted(render_companion(owner, candidate(&discovery, path), &context).unwrap());
    assert_eq!(bytes, b"\n");
    let [
        CompanionFinding::EmptyRender {
            host: "codex",
            message,
        },
    ] = findings.as_slice()
    else {
        panic!("expected one attributed finding, got {findings:?}");
    };
    for part in ["translate", path, "when:"] {
        assert!(message.contains(part), "{message}");
    }
}
