use crate::companions::discover;
use crate::companions::fixtures::{assert_render_error, candidate, emitted, owner, paths, tree};
use crate::diag::WeftError;
use crate::params::{ParamValues, resolve};
use crate::render::{CompanionRender, RenderCtx, render, render_companion};
use crate::test_support::Tree;
use minijinja::ErrorKind;
use std::path::Path;
use weaft_hosts::capability::{CLAUDE_CODE, CODEX};

const PLACEHOLDER_PATTERNS: &str = "{% include \"references/missing-pattern.md\" %}\n";

#[test]
fn standalone_markdown_uses_its_skill_context_without_parent_locals() {
    let tree = Tree::collection("companion-owning-context", "");
    tree.file(
        "plugins/alpha/skills/translate/SKILL.md",
        "---\nname: translate\ndescription: Translate.\n---\n{% set parent_only = 'no' %}",
    )
    .file(
        "plugins/alpha/skills/translate/references/context.md",
        concat!(
            "prefix  {{- 'trimmed' }}\n",
            "{{ project.name }}/{{ plugin.name }}/{{ skill.name }}/{{ params.topic }}\n",
            "{{ host.id }}/{{ host.kind.disposition }}/{{ host.supports.skill }}\n",
            "{% include 'value.md' %}",
            "{% include 'fragments/value.md' %}",
            "{% if parent_only is undefined %}fresh{% endif %}\n",
            "{{ ask('Which language?') }}\n",
        ),
    )
    .file("plugins/alpha/skills/translate/value.md", "skill-local\n")
    .file("plugins/alpha/value.md", "wrong plugin root\n")
    .file("value.md", "wrong project root\n")
    .file("fragments/value.md", "project-fragment\n");
    let project = tree.load().unwrap();
    let unit = project.units()[1];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let params = resolve(
        &unit.info().parameters,
        &[("topic".into(), "French".into())],
    )
    .unwrap();
    let file = candidate(&discovery, "references/context.md");
    for (host, host_line, ask) in [
        (
            &CODEX,
            "codex/native/true",
            "Ask the user before crossing the sandbox boundary; Codex gates approvals itself. Ask the user: \"Which language?\".",
        ),
        (
            &CLAUDE_CODE,
            "claude-code/native/true",
            "Use the `AskUserQuestion` tool to ask the user: \"Which language?\".",
        ),
    ] {
        let context = RenderCtx::for_unit(unit, host, &params);
        assert_eq!(render(owner, &context).unwrap(), "");
        let (bytes, findings) = emitted(render_companion(owner, file, &context).unwrap());
        assert_eq!(
            bytes,
            format!(
                "prefixtrimmed\nd/alpha/translate/French\n{host_line}\nskill-local\nproject-fragment\nfresh\n{ask}\n"
            )
            .into_bytes()
        );
        assert!(findings.is_empty());
    }
}

#[test]
fn matching_plugin_candidates_keep_distinct_authored_paths_through_render() {
    let tree = Tree::collection("companion-cross-unit-provenance", "");
    tree.prose("plugins/alpha/skills/translate/SKILL.md")
        .prose("plugins/beta/skills/translate/SKILL.md")
        .file(
            "plugins/alpha/skills/translate/references/common.md",
            "---\nwhen: host.id == 'codex'\n---\nAlpha notes\n",
        )
        .file(
            "plugins/beta/skills/translate/references/common.md",
            "Beta notes\n",
        );
    let project = tree.load().unwrap();
    let units = project.units();
    let params = ParamValues::new();
    for (name, source, owning_source, expected) in [
        (
            "alpha",
            "plugins/alpha/skills/translate/references/common.md",
            "plugins/alpha/skills/translate/SKILL.md",
            b"Alpha notes\n".as_slice(),
        ),
        (
            "beta",
            "plugins/beta/skills/translate/references/common.md",
            "plugins/beta/skills/translate/SKILL.md",
            b"Beta notes\n",
        ),
    ] {
        let unit = *units
            .iter()
            .find(|unit| unit.plugin_name() == Some(name))
            .unwrap();
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        assert_eq!(paths(&discovery), ["references/common.md"]);
        let file = candidate(&discovery, "references/common.md");
        assert_eq!(file.source_path, Path::new(source));
        assert_eq!(file.owner_source_path, Path::new(owning_source));
        let codex = RenderCtx::for_unit(unit, &CODEX, &params);
        let (bytes, findings) = emitted(render_companion(owner, file, &codex).unwrap());
        assert_eq!(bytes, expected);
        assert!(findings.is_empty());

        let claude = RenderCtx::for_unit(unit, &CLAUDE_CODE, &params);
        let result = render_companion(owner, file, &claude).unwrap();
        if name == "alpha" {
            assert!(matches!(
                result,
                CompanionRender::Omitted { when } if when == "host.id == 'codex'"
            ));
        } else {
            let (bytes, findings) = emitted(result);
            assert_eq!(bytes, expected);
            assert!(findings.is_empty());
        }
    }
}

#[test]
fn render_rejects_crossed_companion_owners_and_unit_contexts() {
    let tree = Tree::collection("companion-crossed-render", "");
    for name in ["alpha", "beta"] {
        let dir = format!("plugins/{name}/skills/translate");
        tree.prose(&format!("{dir}/SKILL.md"))
            .file(&format!("{dir}/common.md"), "{{ plugin.name }}");
    }
    let project = tree.load().unwrap();
    let units = project.units();
    let [project_unit, alpha, beta] = units.as_slice() else {
        panic!("expected the project and both plugins");
    };
    let alpha_owner = owner(*alpha);
    let beta_owner = owner(*beta);
    let discovery = discover(alpha_owner, *alpha).unwrap();
    let file = candidate(&discovery, "common.md");
    let params = ParamValues::new();
    for (owner, unit) in [
        (beta_owner, *beta),
        (alpha_owner, *beta),
        (alpha_owner, *project_unit),
    ] {
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        let error = render_companion(owner, file, &context).unwrap_err();
        let source = assert_render_error(
            error,
            "codex",
            "translate/common.md",
            ErrorKind::InvalidOperation,
        );
        assert!(
            source
                .to_string()
                .contains(&file.owner_source_path.display().to_string()),
            "{source}"
        );
    }
}

#[test]
fn standalone_markdown_render_error_has_typed_host_and_preserves_missing_include_cause() {
    let tree = tree("companion-typed-host", PLACEHOLDER_PATTERNS);
    tree.file(
        "skills/translate/references/placeholder-patterns.md",
        PLACEHOLDER_PATTERNS,
    );
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let file = candidate(&discovery, "references/placeholder-patterns.md");
    let params = ParamValues::new();
    for (host, id) in [(&CODEX, "codex"), (&CLAUDE_CODE, "claude-code")] {
        let context = RenderCtx::for_unit(unit, host, &params);
        let Err(companion_error) = render_companion(owner, file, &context) else {
            panic!("the companion's missing include rendered successfully on {id}");
        };
        let ordinary_error = render(owner, &context).unwrap_err();
        for (error, label) in [
            (
                companion_error,
                "translate/references/placeholder-patterns.md",
            ),
            (ordinary_error, "translate"),
        ] {
            assert!(
                error.to_string().contains(&format!("{id}: {label}")),
                "{error}"
            );
            let source = assert_render_error(error, id, label, ErrorKind::TemplateNotFound);
            assert!(source.to_string().contains("references/missing-pattern.md"));
        }
    }
}

#[test]
fn invalid_registered_fragment_preserves_claude_host_and_syntax_cause() {
    let tree = tree("companion-fragment-registration-error", "unused\n");
    let fragment = "fragments/bad.j2";
    tree.file(fragment, "{% broken");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CLAUDE_CODE, &params);
    let error = render(owner(unit), &context).unwrap_err();
    assert_render_error(error, "claude-code", fragment, ErrorKind::SyntaxError);
}

#[test]
#[cfg(unix)]
fn escaped_fragment_root_preserves_claude_host_and_containment_cause() {
    use crate::companions::fixtures::error_chain;
    use std::os::unix::fs::symlink;

    let outside = Tree::new("companion-fragment-escape-target", "");
    outside.file("external.j2", "{% include 'local.md' %}");
    let tree = Tree::collection("companion-fragment-containment-error", "");
    tree.file(
        "plugins/alpha/skills/translate/SKILL.md",
        "---\nname: translate\ndescription: Translate.\n---\n{% include 'fragments/external.j2' %}",
    )
    .file(
        "plugins/alpha/skills/translate/local.md",
        "Local companion.",
    );
    symlink(outside.root(), tree.root().join("fragments")).unwrap();
    let project = tree.load().unwrap();
    let unit = project.units()[1];
    let discovery_error = discover(owner(unit), unit).unwrap_err();
    assert!(error_chain(&discovery_error).contains("resolves outside the project"));
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CLAUDE_CODE, &params);
    let error = render(owner(unit), &context).unwrap_err();
    let source = assert_render_error(
        error,
        "claude-code",
        "fragments",
        ErrorKind::InvalidOperation,
    );
    assert!(
        source.to_string().contains("resolves outside the project"),
        "{source}"
    );
}

#[test]
fn retained_companion_body_rejects_undefined_interpolation_like_ordinary_skill() {
    let body = "Result: {{ params.missing_host }}\n";
    let tree = tree("companion-strict-body", body);
    tree.file(
        "skills/translate/strict.md",
        &format!("---\nwhen: host.id == 'codex'\n---\n{body}"),
    );
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    let ordinary_error = render(owner, &context).unwrap_err();
    assert_render_error(
        ordinary_error,
        "codex",
        "translate",
        ErrorKind::UndefinedError,
    );
    let Err(error) = render_companion(owner, candidate(&discovery, "strict.md"), &context) else {
        panic!("the retained companion accepted an undefined interpolation");
    };
    assert_render_error(
        error,
        "codex",
        "translate/strict.md",
        ErrorKind::UndefinedError,
    );
}

#[test]
fn invalid_utf8_markdown_keeps_inventory_and_fails_when_rendered() {
    let tree = tree("companion-invalid-utf8", "root");
    std::fs::write(tree.root().join("skills/translate/invalid.md"), [0xff]).unwrap();
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let file = candidate(&discovery, "invalid.md");
    let params = ParamValues::new();
    let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
    let Err(WeftError::Read { path, source }) = render_companion(owner, file, &ctx) else {
        panic!("invalid UTF-8 in Markdown did not yield a read error");
    };
    assert!(path.ends_with("skills/translate/invalid.md"), "{path:?}");
    assert_eq!(source.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn standalone_fences_accept_bom_crlf_empty_escape_and_unclosed_prose() {
    let tree = tree("companion-header-fences", "root");
    tree.file(
        "skills/translate/bom.md",
        "\u{feff}---\r\nwhen: host_is(\"codex\")\r\n---\r\nbody\n",
    )
    .file(
        "skills/translate/escape.md",
        "---\n---\n---\nname: literal\n---\n{{ host.id }}\n",
    )
    .file(
        "skills/translate/prose.md",
        "---\nwhen: false\n{{ host.id }}\n",
    );
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    for (path, expected) in [
        ("bom.md", b"body\n".as_slice()),
        ("escape.md", b"---\nname: literal\n---\ncodex\n"),
        ("prose.md", b"---\nwhen: false\ncodex\n"),
    ] {
        let (bytes, findings) =
            emitted(render_companion(owner, candidate(&discovery, path), &context).unwrap());
        assert_eq!(bytes, expected, "{path}");
        assert!(findings.is_empty());
    }
}

#[test]
fn malformed_and_non_string_headers_fail_before_rendering_the_body() {
    for (tag, header, help) in [
        ("companion-unknown-key", "name: nope", "name"),
        ("companion-bool-header", "when: false", "expression"),
        ("companion-seq-header", "- when", "mapping"),
        ("companion-malformed-yaml", "when: [", "when"),
    ] {
        let tree = tree(tag, "root");
        tree.file(
            "skills/translate/bad.md",
            &format!("---\n{header}\n---\n{{% broken"),
        );
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let owner = owner(unit);
        let discovery = discover(owner, unit).unwrap();
        let params = ParamValues::new();
        let context = RenderCtx::for_unit(unit, &CODEX, &params);
        let Err(error) = render_companion(owner, candidate(&discovery, "bad.md"), &context) else {
            panic!("{tag} parsed and rendered");
        };
        assert!(matches!(&error, WeftError::Frontmatter { .. }), "{error:?}");
        let message = format!("{error:?}");
        assert!(
            message.contains("bad.md") && message.contains(help),
            "{message}"
        );
    }
}
