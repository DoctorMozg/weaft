//! `template_imports` entry points, render scope and failures through the `weaft` binary.

#[expect(dead_code, reason = "this suite uses only part of the shared fixture")]
mod template_imports_support;

use assert_cmd::Command;
use std::fs;
use std::path::Path;
use template_imports_support::mozg::WRAPPER;
use template_imports_support::{Fixture, flat_stderr, stderr, stdout, tree, weaft};
use weaft_core::template_imports::OPS_PUBLIC;

const T3: &str = "parameters: {t3: {type: bool, default: false}}\n";
const APPROVALS: &str =
    "template_imports:\n  - {from: fragments/approvals.j2, names: [approve_plan]}\n";

fn manifest(fx: &Fixture, hosts: &str, tail: &str) {
    fx.write(
        "weaft.yaml",
        &format!("name: d\nversion: 0.1.0\ntargets: {{supported: [{hosts}]}}\n{tail}"),
    );
}

fn prose(name: &str, extra: &str, body: &str) -> String {
    format!("---\nname: {name}\ndescription: d\n{extra}---\n{body}")
}

/// A flat project with the approvals wrapper declared.
fn approvals(fx: &Fixture, hosts: &str) {
    manifest(fx, hosts, &format!("{T3}{APPROVALS}"));
    fx.write("fragments/approvals.j2", WRAPPER);
}

fn read(fx: &Fixture, rel: &str) -> String {
    fs::read_to_string(fx.root().join(rel)).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

fn build(fx: &Fixture) {
    let out = weaft(fx.root(), &["build", "--out", "dist"]);
    assert!(out.status.success(), "build failed:\n{}", stderr(&out));
}

#[test]
fn entry_points_get_bindings() {
    let fx = Fixture::new();
    approvals(&fx, "claude-code");
    let call = "{{ approve_plan() }}";
    fx.write("skills/s/SKILL.md", &prose("s", "", call));
    fx.write("agents/a.md", &prose("a", "", call));
    fx.write("instructions/rules.md", &prose("rules", "", call));
    fx.write("skills/s/phases/p.md", call);
    build(&fx);
    for rel in [
        "dist/claude-code/skills/s/SKILL.md",
        "dist/claude-code/agents/a.md",
        "dist/claude-code/CLAUDE.md",
        "dist/claude-code/skills/s/phases/p.md",
    ] {
        assert!(read(&fx, rel).contains("Approve this plan?"), "{rel}");
    }

    let collection = Fixture::new();
    manifest(
        &collection,
        "codex",
        &format!(
            "{T3}{APPROVALS}plugins_dir: plugins\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\n"
        ),
    );
    collection.write("fragments/approvals.j2", WRAPPER);
    collection.write(
        "plugins/review/plugin.yaml",
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n",
    );
    collection.write(
        "plugins/review/skills/review/SKILL.md",
        &prose("review", "", "Review files.\n"),
    );
    collection.write("plugins/review/README.md.j2", call);
    build(&collection);
    assert!(
        read(&collection, "dist/codex/plugins/review/README.md").contains("Approve this plan?")
    );

    // `ask` stays outside plugin Markdown even when other names are declared.
    collection.write("plugins/review/README.md.j2", "{{ ask(\"q\") }}");
    let out = weaft(collection.root(), &["build", "--out", "dist"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        flat_stderr(&out)
            .contains("the `ask` macro requires an explicit import in plugin Markdown"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn declared_module_sees_ask_and_dispatch() {
    let body = "{{ q() }}\n{{ d() }}";
    let mut outputs = Vec::new();
    for declared in [false, true] {
        let fx = Fixture::new();
        let tail = if declared {
            "template_imports:\n  - {from: fragments/q.j2, names: [q, d]}\n"
        } else {
            ""
        };
        manifest(&fx, "claude-code", tail);
        fx.write(
            "fragments/q.j2",
            "{% macro q() %}{{ ask(\"hi\") }}{% endmacro %}{% macro d() %}{{ dispatch is defined }}{% endmacro %}",
        );
        let source = if declared {
            body.to_owned()
        } else {
            format!("{{% from \"fragments/q.j2\" import q, d %}}{body}")
        };
        fx.write("skills/s/SKILL.md", &prose("s", "", &source));
        build(&fx);
        let text = read(&fx, "dist/claude-code/skills/s/SKILL.md");
        assert!(
            text.contains("Use the `AskUserQuestion` tool to ask the user: \"hi\"."),
            "declared={declared}\n{text}"
        );
        assert!(text.contains("true"), "declared={declared}\n{text}");
        outputs.push(text);
    }
    assert_eq!(outputs[0], outputs[1]);
}

#[test]
fn when_condition_cannot_see_import_helpers() {
    let fx = Fixture::new();
    approvals(&fx, "claude-code");
    fx.write("skills/s/SKILL.md", &prose("s", "", "Plain"));
    fx.write(
        "skills/s/phases/a.md",
        "---\nwhen: _weaft_import is not defined\n---\nPHASE ON",
    );
    build(&fx);
    assert!(read(&fx, "dist/claude-code/skills/s/phases/a.md").contains("PHASE ON"));
}

#[test]
fn inactive_target_skips_binding() {
    let fx = Fixture::new();
    manifest(
        &fx,
        "claude-code, codex",
        "template_imports:\n  - {from: fragments/h.j2, names: [helper]}\n",
    );
    fx.write(
        "fragments/h.j2",
        "{% macro helper() %}ok{% endmacro %}{% if host.id == \"codex\" %}{% set helper = \"not callable\" %}{% endif %}",
    );
    fx.write(
        "skills/s/SKILL.md",
        &prose("s", "targets: {supported: [claude-code]}\n", "Plain"),
    );
    build(&fx);

    fx.write(
        "skills/s/SKILL.md",
        &prose("s", "targets: {supported: [claude-code, codex]}\n", "Plain"),
    );
    let out = weaft(fx.root(), &["build", "--out", "dist"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        flat_stderr(&out)
            .contains("template_imports[0]: `helper` from `fragments/h.j2` is not callable"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn module_evaluated_once_per_render() {
    for declared in [false, true] {
        let fx = Fixture::new();
        let (tail, body) = if declared {
            (
                "template_imports:\n  - {from: fragments/count.j2, names: [helper]}\n",
                "{{ helper() }}".to_owned(),
            )
        } else {
            (
                "",
                "{%- from \"fragments/count.j2\" import helper -%}{{ helper() }}".to_owned(),
            )
        };
        manifest(&fx, "claude-code", tail);
        fx.write(
            "fragments/count.j2",
            "{{ _ops_warn(\"evaluated\") }}{% macro helper() %}h{% endmacro %}",
        );
        fx.write("skills/s/SKILL.md", &prose("s", "", &body));
        let out = weaft(fx.root(), &["build", "--out", "dist"]);
        let err = stderr(&out);
        assert!(out.status.success(), "declared={declared}\n{err}");
        assert_eq!(
            err.lines()
                .filter(|line| line.contains("evaluated (s → claude-code)"))
                .count(),
            1,
            "declared={declared}\n{err}"
        );
    }
}

const COLLECTION: &str =
    "plugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n";

fn review_plugin(fx: &Fixture) {
    fx.write(
        "plugins/review/plugin.yaml",
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n",
    );
    fx.write(
        "plugins/review/skills/review/SKILL.md",
        &prose("review", "", "Review files.\n"),
    );
}

/// Line numbers were measured on the f687643 binary with and without a declaration.
#[test]
fn diagnostic_line_unchanged() {
    let body = "a\nb\n{{ nope }}";
    for declared in [false, true] {
        let tail = if declared {
            "template_imports:\n  - {from: weaft/ops.j2, names: [confirm]}\n"
        } else {
            ""
        };
        for (case, label, line) in [
            ("skill", "s", 4),
            ("agent", "a", 4),
            ("instruction", "rules", 3),
            ("companion", "s/phases/p.md", 3),
            ("plugin README", "plugins/review/README.md.j2", 3),
        ] {
            let fx = Fixture::new();
            match case {
                "skill" => fx.write("skills/s/SKILL.md", &prose("s", "", body)),
                "agent" => fx.write("agents/a.md", &prose("a", "", body)),
                "instruction" => fx.write("instructions/rules.md", &prose("rules", "", body)),
                "companion" => {
                    fx.write("skills/s/SKILL.md", &prose("s", "", "Plain."));
                    fx.write("skills/s/phases/p.md", body);
                },
                _ => {
                    review_plugin(&fx);
                    fx.write("plugins/review/README.md.j2", body);
                },
            }
            let collection = if case == "plugin README" {
                COLLECTION
            } else {
                ""
            };
            manifest(&fx, "codex", &format!("{collection}{tail}"));
            let out = weaft(fx.root(), &["preview", "--target", "codex"]);
            let err = flat_stderr(&out);
            let context = format!("{case} declared={declared}\n{}", stderr(&out));
            assert_eq!(out.status.code(), Some(1), "{context}");
            assert!(
                err.contains(&format!("template render failed for codex: {label}")),
                "{context}"
            );
            assert!(
                err.contains(&format!("undefined value (in <string>:{line})")),
                "{context}"
            );
        }
    }
}

/// Raw companions, raw plugin files and frontmatter keep their `{{ }}` text under a declaration.
#[test]
fn raw_text_ignores_declared_names() {
    let mut trees = Vec::new();
    for declared in [false, true] {
        let fx = Fixture::new();
        let tail = if declared {
            "template_imports:\n  - {from: fragments/h.j2, names: [helper]}\n"
        } else {
            ""
        };
        manifest(&fx, "claude-code, codex", &format!("{COLLECTION}{tail}"));
        fx.write("fragments/h.j2", "{% macro helper() %}H{% endmacro %}");
        review_plugin(&fx);
        fx.write(
            "plugins/review/skills/review/SKILL.md",
            "---\nname: review\ndescription: \"Calls {{ helper() }} later.\"\n---\nReview files.\n",
        );
        let run = "#!/bin/sh\necho \"{{ helper() }} {% raw %}\"\n";
        let tool = "#!/bin/sh\necho \"{{ helper() }}\"\n";
        fx.write("plugins/review/skills/review/scripts/run.sh", run);
        fx.write("plugins/review/scripts/tool.sh", tool);
        build(&fx);
        for host in ["claude-code", "codex"] {
            let plugin = format!("dist/{host}/plugins/review");
            assert_eq!(
                read(&fx, &format!("{plugin}/skills/review/scripts/run.sh")),
                run
            );
            assert_eq!(read(&fx, &format!("{plugin}/scripts/tool.sh")), tool);
            assert_eq!(
                read(&fx, &format!("{plugin}/skills/review/SKILL.md")),
                "---\nname: review\ndescription: Calls {{ helper() }} later.\n---\n\nReview files.\n",
                "{host} declared={declared}"
            );
        }
        trees.push(tree(&fx.root().join("dist")));
    }
    assert_eq!(trees[0], trees[1]);
}

/// Commands drop on every host, so a missing export in their only module is never evaluated.
#[test]
fn dropped_command_skips_declared_modules() {
    let mut outputs = Vec::new();
    for declared in [false, true] {
        let fx = Fixture::new();
        let tail = if declared {
            "template_imports:\n  - {from: fragments/bad.j2, names: [helper]}\n"
        } else {
            ""
        };
        manifest(&fx, "claude-code, codex", tail);
        fx.write("fragments/bad.j2", "{% macro other() %}O{% endmacro %}");
        fx.write("commands/c.md", &prose("c", "", "{{ helper() }}\n"));
        let mut runs = Vec::new();
        for args in [
            &["build", "--out", "dist"][..],
            &["preview", "--target", "codex"][..],
            &["lint"][..],
            &["tokens"][..],
        ] {
            let out = weaft(fx.root(), args);
            let err = stderr(&out);
            assert!(out.status.success(), "{args:?} declared={declared}\n{err}");
            if args[0] != "tokens" {
                assert!(
                    err.contains("[WLC001 dropped]: command `c`"),
                    "{args:?} declared={declared}\n{err}"
                );
            }
            runs.push((stdout(&out), err));
        }
        assert!(tree(&fx.root().join("dist")).is_empty());
        outputs.push(runs);
    }
    assert_eq!(outputs[0], outputs[1]);
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if entry.file_name() != "dist" {
                copy_dir(&entry.path(), &target);
            }
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn legacy_render_is_byte_identical() {
    let fx = Fixture::new();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/portable-operations");
    copy_dir(&example, fx.root());
    build(&fx);
    let manifest = read(&fx, "weaft.yaml");
    fx.write("weaft.yaml", &format!("{manifest}\ntemplate_imports: []\n"));
    let out = weaft(fx.root(), &["build", "--out", "dist2"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        tree(&fx.root().join("dist2")),
        tree(&fx.root().join("dist"))
    );
}

const LEGACY_SKILL: &str = "Skill for {{ host.id }}, tone {{ params.tone }}.
{% if host.id == \"codex\" %}Codex line.{% else %}Other line.{% endif %}
{{ ask(\"Proceed?\") }}
Read phases/p.md.
";
const CLAUDE_ASK: &str = "Use the `AskUserQuestion` tool to ask the user:";
const CODEX_ASK: &str = "Ask the user before crossing the sandbox boundary; Codex gates approvals itself. Ask the user:";

/// Exact files the f687643 binary built for the legacy fixtures (repro in tests.md).
fn legacy_golden() -> Vec<(String, String)> {
    let skill = |host: &str, line: &str, ask: &str| {
        format!(
            "---\nname: s\ndescription: Legacy skill.\n---\n\nSkill for {host}, tone calm.\n{line}\n{ask} \"Proceed?\".\nRead phases/p.md.\n"
        )
    };
    let phase = |host: &str, ask: &str| format!("Phase for {host} with s.\n{ask} \"Continue?\".\n");
    [
        (
            "flat/claude-code/CLAUDE.md",
            "Rules for claude-code in legacy.\n".to_owned(),
        ),
        (
            "flat/claude-code/agents/a.md",
            "---\nname: a\ndescription: Legacy agent.\n---\n\nAgent on claude-code.\n".to_owned(),
        ),
        (
            "flat/claude-code/skills/s/SKILL.md",
            skill("claude-code", "Other line.", CLAUDE_ASK),
        ),
        (
            "flat/claude-code/skills/s/phases/p.md",
            phase("claude-code", CLAUDE_ASK),
        ),
        (
            "flat/codex/.agents/skills/s/SKILL.md",
            skill("codex", "Codex line.", CODEX_ASK),
        ),
        (
            "flat/codex/.agents/skills/s/phases/p.md",
            phase("codex", CODEX_ASK),
        ),
        (
            "flat/codex/.codex/agents/a.toml",
            "description = \"Legacy agent.\"\ndeveloper_instructions = \"\"\"\nAgent on codex.\n\"\"\"\nname = \"a\"\n"
                .to_owned(),
        ),
        ("flat/codex/AGENTS.md", "Rules for codex in legacy.\n".to_owned()),
        (
            "plugins/claude-code/plugins/review/README.md",
            "# review\n\nBuilt for claude-code, version 1.0.0.\n".to_owned(),
        ),
        (
            "plugins/codex/plugins/review/README.md",
            "# review\n\nBuilt for codex, version 1.0.0.\n".to_owned(),
        ),
    ]
    .into_iter()
    .map(|(rel, text)| (rel.to_owned(), text))
    .collect()
}

/// Builds the legacy fixtures with `tail` appended to each manifest; returns both output trees.
type Tree = Vec<(String, Vec<u8>)>;

fn legacy_build(tail: &str) -> (Tree, Tree) {
    let flat = Fixture::new();
    manifest(
        &flat,
        "claude-code, codex",
        &format!("parameters: {{tone: {{type: string, default: calm}}}}\n{tail}"),
    );
    flat.write(
        "skills/s/SKILL.md",
        &prose("s", "", LEGACY_SKILL).replace("description: d", "description: Legacy skill."),
    );
    flat.write(
        "skills/s/phases/p.md",
        "Phase for {{ host.id }} with {{ skill.name }}.\n{{ ask(\"Continue?\") }}\n",
    );
    flat.write(
        "agents/a.md",
        "---\nname: a\ndescription: Legacy agent.\n---\nAgent on {{ host.id }}.\n",
    );
    flat.write(
        "instructions/rules.md",
        "---\nname: rules\ndescription: Legacy rules.\n---\nRules for {{ host.id }} in {{ project.name }}.\n",
    );
    flat.write(
        "weaft.yaml",
        &read(&flat, "weaft.yaml").replace("name: d\n", "name: legacy\n"),
    );
    build(&flat);

    let plugins = Fixture::new();
    manifest(
        &plugins,
        "claude-code, codex",
        &format!("{COLLECTION}{tail}"),
    );
    review_plugin(&plugins);
    plugins.write(
        "plugins/review/README.md.j2",
        "# {{ plugin.name }}\n\nBuilt for {{ host.id }}, version {{ plugin.version }}.\n",
    );
    build(&plugins);
    (
        tree(&flat.root().join("dist")),
        tree(&plugins.root().join("dist")),
    )
}

#[test]
fn legacy_output_matches_baseline() {
    let (flat, plugins) = legacy_build("");
    let as_text = |prefix: &str, files: &[(String, Vec<u8>)]| -> Vec<(String, String)> {
        files
            .iter()
            .map(|(rel, bytes)| {
                let text = String::from_utf8(bytes.clone()).expect("utf-8 output");
                (format!("{prefix}/{rel}"), text)
            })
            .collect()
    };
    let golden = legacy_golden();
    // The flat tree is anchored whole; the collection by its rendered READMEs.
    let mut built = as_text("flat", &flat);
    built.extend(
        as_text("plugins", &plugins)
            .into_iter()
            .filter(|(rel, _)| rel.ends_with("README.md")),
    );
    built.sort();
    let mut expected = golden;
    expected.sort();
    assert_eq!(built, expected);

    assert_eq!(legacy_build("template_imports: []\n"), (flat, plugins));
}

#[test]
fn every_public_op_binds() {
    let fx = Fixture::new();
    manifest(
        &fx,
        "claude-code",
        &format!(
            "template_imports:\n  - {{from: weaft/ops.j2, names: [{}]}}\n",
            OPS_PUBLIC.join(", ")
        ),
    );
    fx.write("skills/s/SKILL.md", &prose("s", "", "Plain."));
    build(&fx);
}

#[test]
fn bare_manifest_path_resolves_fragments() {
    let fx = Fixture::new();
    approvals(&fx, "claude-code");
    fx.write("skills/s/SKILL.md", &prose("s", "", "{{ approve_plan() }}"));
    // The shared runner appends an absolute --manifest-path, so run the binary directly.
    Command::new(env!("CARGO_BIN_EXE_weaft"))
        .current_dir(fx.root())
        .args(["build", "--manifest-path", "weaft.yaml", "--out", "dist"])
        .assert()
        .success();
    assert!(read(&fx, "dist/claude-code/skills/s/SKILL.md").contains("Approve this plan?"));
}

#[test]
fn bad_declaration_fails_every_command() {
    let fx = Fixture::new();
    manifest(
        &fx,
        "claude-code, codex",
        "template_imports:\n  - {from: weaft/ops.j2, names: [_x]}\n",
    );
    fx.write("skills/s/SKILL.md", &prose("s", "", "Plain."));
    let elsewhere = Fixture::new();
    let zip = elsewhere.root().join("b.zip");
    let root = fx.root().to_str().unwrap();
    let zip = zip.to_str().unwrap();
    for args in [
        &["build", "--out", "dist"][..],
        &["preview", "--target", "codex"][..],
        &["lint"][..],
        &["tokens"][..],
        &["bundle-source", root, "--out", zip][..],
    ] {
        let out = weaft(fx.root(), args);
        assert!(!out.status.success(), "{args:?} must fail");
        assert!(
            flat_stderr(&out).contains("template_imports[0]: private name `_x`"),
            "{args:?}\n{}",
            stderr(&out)
        );
    }
}
