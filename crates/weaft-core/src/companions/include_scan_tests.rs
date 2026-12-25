use super::fixtures::{candidate, emitted, owner, paths, tree};
use super::{CompanionFinding, discover};
use crate::diag::WeftError;
use crate::params::{ParamValues, resolve};
use crate::render::{CompanionRender, RenderCtx, render, render_companion};
use crate::test_support::Tree;
use minijinja::ErrorKind;
use weaft_hosts::capability::CODEX;

fn static_resolution_tree() -> Tree {
    let tree = tree(
        "companion-static-resolution",
        concat!(
            "{# {% include 'comment.md' %} #}\n",
            "{% raw %}{% include 'raw.md' %}{% endraw %}\n",
            "{% import 'macros.md' as m %}\n",
            "{% from 'from.j2' import word %}\n",
            "{% import 'fragments/macro.j2' as f %}\n",
            "{{ m.word() }}{{ word() }}{{ f.word() }}\n",
            "{% include 'fragments/fallback.md' %}\n",
            "{% include 'fragments/shadow.md' %}\n",
            "{% if false %}{% include './dot-prefix.md' %}{% endif %}\n",
        ),
    );
    for (path, contents) in [
        ("comment.md", "notice"),
        ("raw.md", "raw tag"),
        ("header.md", "quoted header example"),
        (
            "header-demo.md",
            "---\nwhen: >-\n  '{% include \"header.md\" %}' is string\n---\nhello",
        ),
        (
            "macros.md",
            "{% macro word() %}{%- include 'import-leaf.md' -%}{% endmacro %}",
        ),
        (
            "from.j2",
            "{% macro word() %}{% include 'from-leaf.md' %}{% endmacro %}",
        ),
        ("child.md", "{% extends 'base.j2' %}"),
        ("base.j2", "{% include 'extends-leaf.md' %}"),
        ("import-leaf.md", "import"),
        ("from-leaf.md", "from"),
        ("extends-leaf.md", "extends"),
        ("fragment-leaf.j2", "{% include 'inner.md' %}"),
        ("inner.md", "fragment"),
        ("unreferenced.j2", "{% include 'unreferenced-leaf.md' %}"),
        (
            "unreferenced-leaf.md",
            "Only the unreferenced raw file mentions me",
        ),
        ("fragments/fallback.md", "fallback"),
        ("fragments/shadow.md", "local shadow"),
        ("dot-prefix.md", "unresolvable dot prefix"),
    ] {
        tree.file(&format!("skills/translate/{path}"), contents);
    }
    tree.file(
        "fragments/macro.j2",
        "{% macro word() %}{% include 'fragment-leaf.j2' %}{% endmacro %}",
    )
    .file("fragments/shadow.md", "registered fragment");
    tree
}

#[test]
fn static_scan_uses_actual_resolution_and_retains_other_template_operations() {
    let tree = static_resolution_tree();
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    assert_eq!(
        paths(&discovery),
        [
            "base.j2",
            "child.md",
            "comment.md",
            "dot-prefix.md",
            "fragments/shadow.md",
            "from.j2",
            "header-demo.md",
            "header.md",
            "macros.md",
            "raw.md",
            "unreferenced-leaf.md",
            "unreferenced.j2",
        ]
    );
    let params = ParamValues::new();
    let output = render(owner, &RenderCtx::for_unit(unit, &CODEX, &params)).unwrap();
    for expected in ["importfromfragment", "fallback", "registered fragment"] {
        assert!(output.contains(expected), "{output}");
    }
    assert!(!output.contains("local shadow"), "{output}");
}

#[test]
fn static_scan_withholds_adjacent_string_literal_targets() {
    let tree = tree(
        "companion-adjacent-literals",
        concat!(
            "{% include \"leaf\" '.md' %}",
            "{% include ((\"paren\" \"\\u002emd\")) ignore missing %}",
            "{% from 'helpers' '.j2' import word %}{{ word() }}",
            "{% include ['missing.md', 'dynamic' '.md'] ignore missing %}",
        ),
    );
    tree.file("skills/translate/leaf.md", "Direct. ")
        .file("skills/translate/paren.md", "Parenthesized. ")
        .file(
            "skills/translate/helpers.j2",
            "{% macro word() %}{% include 'transitive.md' %}{% endmacro %}",
        )
        .file("skills/translate/transitive.md", "Transitive. ")
        .file("skills/translate/dynamic.md", "Fallback.");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let params = ParamValues::new();
    let rendered = render(owner, &RenderCtx::for_unit(unit, &CODEX, &params)).unwrap();
    assert_eq!(rendered, "Direct. Parenthesized. Transitive. Fallback.");

    let discovery = discover(owner, unit).unwrap();
    assert_eq!(paths(&discovery), ["dynamic.md", "helpers.j2"]);
    assert!(matches!(
        discovery.findings.as_slice(),
        [CompanionFinding::DynamicInclude { message }] if message.contains("['missing.md', 'dynamic' '.md']")
    ));
}

#[test]
fn reached_legacy_markdown_keeps_literal_includes_in_its_fence() {
    let tree = tree(
        "companion-reached-legacy-fence",
        "{% include 'legacy.md' %}",
    );
    tree.file(
        "skills/translate/legacy.md",
        "---\nlabel: \"{% include 'leaf.md' %}\"\n---\nLegacy body.",
    )
    .file("skills/translate/leaf.md", "Inlined leaf.");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    assert!(paths(&discovery).is_empty(), "{discovery:?}");
    let params = ParamValues::new();
    let rendered = render(owner, &RenderCtx::for_unit(unit, &CODEX, &params)).unwrap();
    assert!(rendered.contains("Inlined leaf."), "{rendered}");
}

#[test]
fn reached_legacy_raw_block_preserves_runtime_companion() {
    let tree = tree("companion-legacy-raw", "{% include 'legacy.md' %}");
    tree.file(
        "skills/translate/legacy.md",
        concat!(
            "---\nlabel: \"{% raw %}\"\n---\n",
            "{% include 'keep.md' %}\n{% endraw %}\n",
            "{% include 'leaf.md' %}",
        ),
    )
    .file("skills/translate/keep.md", "Standalone runtime file.")
    .file("skills/translate/leaf.md", "Inlined leaf.");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    assert_eq!(
        render(owner, &context).unwrap(),
        "---\nlabel: \"\"\n---\n{% include 'keep.md' %}\n\nInlined leaf."
    );
    let discovery = discover(owner, unit).unwrap();
    assert_eq!(paths(&discovery), ["keep.md"]);
    assert!(discovery.findings.is_empty(), "{discovery:?}");
    let (bytes, _) =
        emitted(render_companion(owner, candidate(&discovery, "keep.md"), &context).unwrap());
    assert_eq!(bytes, b"Standalone runtime file.");
}

#[test]
fn dynamic_include_advisories_count_authored_sites_across_scan_modes() {
    for (tag, authored_tags, expected) in [
        ("single", "{% include chosen %}", 1),
        (
            "repeated",
            "{% include chosen %}\r\n{% include chosen %}",
            2,
        ),
    ] {
        let tree = tree(tag, "{% include 'legacy.md' %}");
        tree.file(
            "skills/translate/legacy.md",
            &format!("\u{feff}---\r\nlabel: Legacy\r\n---\r\n{authored_tags}"),
        );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let discovery = discover(owner(unit), unit).unwrap();
        assert_eq!(discovery.findings.len(), expected, "{discovery:?}");
        for finding in discovery.findings {
            assert!(matches!(
                finding,
                CompanionFinding::DynamicInclude { message }
                    if message.contains("legacy.md") && message.contains("include chosen")
            ));
        }
    }
}

// BEGIN SGO-175 TEMPLATE IMPORTS TESTS
#[test]
fn omitted_companion_skips_template_imports() {
    let tree = Tree::new(
        "companion-template-imports-omitted",
        concat!(
            "parameters:\n  flag:\n    type: bool\n    default: false\n",
            "template_imports:\n  - {from: fragments/h.j2, names: [helper]}\n",
        ),
    );
    tree.file("fragments/h.j2", "{% set helper = \"x\" %}")
        .file(
            "skills/translate/SKILL.md",
            "---\nname: translate\ndescription: Translate.\n---\nPlain",
        )
        .file(
            "skills/translate/phases/gated.md",
            "---\nwhen: params.flag\n---\nOn",
        );
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let file = candidate(&discovery, "phases/gated.md");
    let defaults = resolve(&unit.info().parameters, &[]).unwrap();
    let context = RenderCtx::for_unit(unit, &CODEX, &defaults);
    assert!(matches!(
        render_companion(owner, file, &context).unwrap(),
        CompanionRender::Omitted { when } if when == "params.flag"
    ));
    // Once the companion is active, the non-callable helper must fail its render.
    let overrides = [("flag".into(), "true".into())];
    let params = resolve(&unit.info().parameters, &overrides).unwrap();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    match render_companion(owner, file, &context) {
        Err(WeftError::Render { source, .. }) => {
            assert_eq!(source.kind(), ErrorKind::InvalidOperation, "{source:?}");
            assert_eq!(
                source.detail(),
                Some("template_imports[0]: `helper` from `fragments/h.j2` is not callable")
            );
        },
        Err(other) => panic!("expected a render error, got {other:?}"),
        Ok(_) => panic!("an active companion must evaluate the declared module"),
    }
}
// END SGO-175 TEMPLATE IMPORTS TESTS
