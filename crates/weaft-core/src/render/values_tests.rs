//! What templates see as `host`: host-wide fields, `host.kind` and `host.supports.<kind>`.
//! Printing an unknown field must fail the render.

use super::project_view;
use crate::ir::ProjectInfo;
use crate::render::context::flat_ctx;
use crate::render::fixtures::{project, skill};
use crate::render::render;
use std::collections::BTreeMap;
use std::path::Path;
use weaft_hosts::capability::{AGENTS_MD, CLAUDE_CODE, HostCapabilities};

/// Render a skill body against a host, returning the rendered string (panics on error).
/// Used where a successful render is expected so the assertion is on the output text.
fn rendered(body: &str, host: &HostCapabilities) -> String {
    render(
        &skill(body),
        &flat_ctx(&project(), host, &BTreeMap::new(), Path::new(".")),
    )
    .expect("render must succeed")
}

#[test]
fn host_wide_fact_still_resolves() {
    // Regression: host-wide facts remain addressable as `host.<field>` independently of the
    // kind sub-object (C-TEMPLATE-CONTEXT). The HostView must flatten the host fields.
    let out = rendered("{{ host.display_name }}", &CLAUDE_CODE);
    assert_eq!(out, "Claude Code");
}

#[test]
fn kind_scoped_disposition_resolves_to_the_artifacts_cell() {
    // `host.kind.disposition` must resolve to the cell for the artifact being rendered (a
    // Skill here). Claude's Skill cell is Native, which serializes snake_case to "native"
    // (every capability enum uses `rename_all = "snake_case"`).
    let out = rendered("{{ host.kind.disposition }}", &CLAUDE_CODE);
    assert_eq!(
        out, "native",
        "host.kind.disposition must be the rendered Skill cell's disposition for claude",
    );
}

#[test]
fn kind_scoped_format_resolves_to_the_artifacts_cell() {
    // The other kind-scoped fact: `host.kind.format` is the cell's SerFormat. Claude's Skill
    // cell is YamlFrontmatterMarkdown → snake_case "yaml_frontmatter_markdown".
    let out = rendered("{{ host.kind.format }}", &CLAUDE_CODE);
    assert_eq!(
        out, "yaml_frontmatter_markdown",
        "host.kind.format must be the rendered cell's serialization format",
    );
}

#[test]
fn supports_query_is_true_for_a_natively_supported_kind() {
    // C-TEMPLATE-CONTEXT: a template MUST be able to query whether a host supports a kind.
    // claude-code represents subagents natively → host.supports.subagent is true.
    let out = rendered(
        "{% if host.supports.subagent %}YES{% else %}NO{% endif %}",
        &CLAUDE_CODE,
    );
    assert_eq!(
        out, "YES",
        "claude-code supports subagents → host.supports.subagent true"
    );
}

#[test]
fn supports_query_is_false_for_a_dropped_kind() {
    // agents-md has no subagent primitive (its Subagent cell is Drop) → the support query is
    // false. This is the disposition != Drop derivation made template-visible.
    let out = rendered(
        "{% if host.supports.subagent %}YES{% else %}NO{% endif %}",
        &AGENTS_MD,
    );
    assert_eq!(
        out, "NO",
        "agents-md drops subagents → host.supports.subagent false"
    );
}

#[test]
fn unknown_kind_scoped_field_is_a_hard_render_error_while_real_ones_resolve() {
    // Strict-undefined must apply to the kind sub-object specifically: a *real* kind-scoped
    // field (`host.kind.disposition`) renders, while a typo'd sibling (`host.kind.nonexistent`)
    // is a hard error — not silent empty output. Pinning both in one test keeps the typo check
    // meaningful: it can't pass trivially because `host.kind` is wholly undefined.
    let ok = render(
        &skill("{{ host.kind.disposition }}"),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    );
    assert!(
        ok.is_ok(),
        "a real kind-scoped field (host.kind.disposition) must resolve",
    );

    let typo = render(
        &skill("{{ host.kind.nonexistent }}"),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    );
    assert!(
        typo.is_err(),
        "host.kind.nonexistent must be a hard render error under UndefinedBehavior::Strict",
    );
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
