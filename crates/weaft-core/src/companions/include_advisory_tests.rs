use super::fixtures::{candidate, emitted, error_chain, owner, paths, tree};
use super::{CompanionFinding, discover};
use crate::params::{ParamValues, resolve};
use crate::render::{CompanionRender, RenderCtx, render, render_companion};
use weaft_hosts::capability::{CLAUDE_CODE, CODEX};

#[test]
fn static_scan_warns_for_dynamic_and_only_conditionally_included_targets() {
    let tree = tree(
        "companion-static-advisories",
        concat!(
            "{% if host.id == 'codex' %}{% include 'conditional.md' %}{% endif %}",
            "{% if params.flag %}{% include 'always.md' %}{% endif %}",
            "{% include 'always.md' %}",
            "{% set chosen = 'dynamic.md' %}{% include chosen %}",
        ),
    );
    tree.file(
        "skills/translate/conditional.md",
        "codex branch\n{% include 'conditional-leaf.md' %}",
    )
    .file("skills/translate/conditional-leaf.md", "codex leaf\n")
    .file("skills/translate/always.md", "every host\n")
    .file("skills/translate/dynamic.md", "dynamic\n");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    assert_eq!(paths(&discovery), ["dynamic.md"]);
    assert_eq!(discovery.findings.len(), 3, "{:?}", discovery.findings);
    assert!(
        discovery.findings.iter().any(|finding| matches!(
            finding,
            CompanionFinding::DynamicInclude { message }
                if message.contains("translate") && message.contains("include chosen")
        )),
        "{:?}",
        discovery.findings
    );
    assert!(
        discovery.findings.iter().any(|finding| matches!(
            finding,
            CompanionFinding::ConditionalInclude { message }
                if message.contains("translate") && message.contains("conditional.md")
                    && !message.contains("always.md")
        )),
        "{:?}",
        discovery.findings
    );
    assert!(discovery.findings.iter().any(|finding| matches!(
        finding,
        CompanionFinding::ConditionalInclude { message } if message.contains("conditional-leaf.md")
    )));
    let params = resolve(&unit.info().parameters, &[]).unwrap();
    for (host, expected) in [
        (&CODEX, "codex branch\ncodex leaf\nevery host\ndynamic\n"),
        (&CLAUDE_CODE, "every host\ndynamic\n"),
    ] {
        let context = RenderCtx::for_unit(unit, host, &params);
        assert_eq!(render(owner, &context).unwrap(), expected);
    }
}

#[test]
fn static_scan_warns_for_targets_included_only_inside_loop_macro_or_call_blocks() {
    for (tag, body) in [
        (
            "companion-loop-only",
            "{% for x in [] %}{% include 'phases/loop.md' %}{% endfor %}",
        ),
        (
            "companion-uncalled-macro",
            "{% macro unused() %}{% include 'phases/loop.md' %}{% endmacro %}",
        ),
        (
            "companion-call-block",
            "{% macro wrap() %}{{ caller() }}{% endmacro %}\
             {% call wrap() %}{% include 'phases/loop.md' %}{% endcall %}",
        ),
    ] {
        let tree = tree(tag, body);
        tree.file("skills/translate/phases/loop.md", "loop body\n");
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let discovery = discover(owner(unit), unit).unwrap();
        assert!(paths(&discovery).is_empty(), "{tag}: {discovery:?}");
        assert!(
            matches!(
                discovery.findings.as_slice(),
                [CompanionFinding::ConditionalInclude { message }]
                    if message.contains("translate") && message.contains("phases/loop.md")
            ),
            "{tag}: {discovery:?}"
        );
    }
}

#[test]
fn static_scan_keeps_loop_included_target_unconditional_when_also_included_directly() {
    let tree = tree(
        "companion-loop-and-direct",
        "{% for x in [] %}{% include 'phases/loop.md' %}{% endfor %}\
         {% include 'phases/loop.md' %}",
    );
    tree.file("skills/translate/phases/loop.md", "loop body\n");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let discovery = discover(owner(unit), unit).unwrap();
    assert!(paths(&discovery).is_empty(), "{discovery:?}");
    assert!(discovery.findings.is_empty(), "{discovery:?}");
}

#[test]
fn static_scan_preserves_conditional_advice_in_a_source_only_cycle() {
    let tree = tree("companion-rootless-cycle", "root");
    tree.file(
        "skills/translate/a.md",
        "{% if params.flag %}{% include 'b.md' %}{% endif %}",
    )
    .file("skills/translate/b.md", "{% include 'a.md' %}");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let discovery = discover(owner(unit), unit).unwrap();
    assert!(paths(&discovery).is_empty(), "{discovery:?}");
    assert!(
        matches!(
            discovery.findings.as_slice(),
            [CompanionFinding::ConditionalInclude { message }] if message.contains("`b.md`")
        ),
        "{discovery:?}"
    );
}

#[test]
fn source_only_target_of_omitted_fragment_chain_never_becomes_when_omission() {
    let tree = tree("companion-omitted-transitive", "root");
    tree.file(
        "skills/translate/start.md",
        "---\nwhen: host_is(\"claude-code\")\n---\n{% include 'fragments/branch.j2' %}",
    )
    .file("fragments/branch.j2", "{% include 'leaf.md' %}")
    .file("skills/translate/leaf.md", "leaf inlined\n");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    assert_eq!(paths(&discovery), ["start.md"]);
    let file = candidate(&discovery, "start.md");
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CLAUDE_CODE, &params);
    let (bytes, findings) = emitted(render_companion(owner, file, &context).unwrap());
    assert_eq!(bytes, b"leaf inlined\n");
    assert!(findings.is_empty());
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    assert!(matches!(
        render_companion(owner, file, &context).unwrap(),
        CompanionRender::Omitted { when } if when == r#"host_is("claude-code")"#
    ));
}

#[test]
fn nested_registered_fragment_include_enforces_when_only_when_reached() {
    let caller = "Before\n{% include 'fragments/branch.j2' %}After\n";
    let tree = tree("companion-nested-annotated-fragment", caller);
    tree.file("skills/translate/caller.md", caller)
        .file(
            "fragments/branch.j2",
            "{% if params.flag %}{% include 'fragments/annotated.md' %}{% endif %}",
        )
        .file(
            "fragments/annotated.md",
            "---\nwhen: host.id == 'codex'\n---\nNested body\n",
        );
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let file = candidate(&discovery, "caller.md");

    let defaults = resolve(&unit.info().parameters, &[]).unwrap();
    let skipped = RenderCtx::for_unit(unit, &CODEX, &defaults);
    assert_eq!(render(owner, &skipped).unwrap(), "Before\nAfter\n");
    let (bytes, findings) = emitted(render_companion(owner, file, &skipped).unwrap());
    assert_eq!(bytes, b"Before\nAfter\n");
    assert!(findings.is_empty());

    let enabled = resolve(&unit.info().parameters, &[("flag".into(), "true".into())]).unwrap();
    let reached = RenderCtx::for_unit(unit, &CODEX, &enabled);
    let Err(companion_error) = render_companion(owner, file, &reached) else {
        panic!("the nested annotated fragment rendered in a companion");
    };
    for error in [render(owner, &reached).unwrap_err(), companion_error] {
        let message = error_chain(&error);
        for expected in ["fragments/annotated.md", "when", "{% if"] {
            assert!(message.contains(expected), "{message}");
        }
    }
}

#[test]
fn retained_companion_executes_include_guard_but_preserves_literal_template_prose() {
    let tree = tree("companion-retained-include", "root");
    tree.file(
        "skills/translate/reached.md",
        "{% set name = 'annotated.md' %}{% include name %}",
    )
    .file(
        "skills/translate/annotated.md",
        "---\nwhen: host.id == 'codex'\n---\nsource",
    )
    .file(
        "skills/translate/escapes.md",
        r#"{% raw %}{{ x }}{% endraw %} / {{ "{#" }}{# silent #}"#,
    );
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    let Err(error) = render_companion(owner, candidate(&discovery, "reached.md"), &context) else {
        panic!("the reached annotated include was accepted");
    };
    let message = error_chain(&error);
    for expected in ["translate/reached.md", "annotated.md", "{% if"] {
        assert!(message.contains(expected), "{message}");
    }
    let (bytes, findings) =
        emitted(render_companion(owner, candidate(&discovery, "escapes.md"), &context).unwrap());
    assert_eq!(bytes, b"{{ x }} / {#");
    assert!(findings.is_empty());
}
