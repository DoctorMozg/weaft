//! Mozg-shaped projects: declared `template_imports` against equivalent explicit imports.

use std::fs;

use std::path::Path;

use crate::support::template_imports::mozg::{FLAT_WORKFLOWS, WORKFLOWS, flat_mozg, mozg};

use crate::support::template_imports::{Fixture, flat_stderr, stderr, stdout, tree, weaft};

type Builder = fn(&Path, bool);

const LAYOUTS: [(&str, Builder); 2] = [("collection", mozg), ("flat", flat_mozg)];

const WLT002: &str =
    "warning[WLT002 unused-parameter]: parameter `t3` is declared but never referenced";

const WLT002_HELP: &str = "  help: reference it as {{ params.t3 }} or remove it";

fn fixture(builder: Builder, declared: bool) -> Fixture {
    let fx = Fixture::new();
    builder(fx.root(), declared);
    fx
}

fn read(fx: &Fixture, rel: &str) -> String {
    fs::read_to_string(fx.root().join(rel)).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

fn build(fx: &Fixture, out: &str, t3: bool) -> std::process::Output {
    let param = format!("t3={t3}");
    let output = weaft(fx.root(), &["build", "--out", out, "--param", &param]);
    assert!(
        output.status.success(),
        "build failed:\n{}",
        stderr(&output)
    );
    output
}

fn assert_in_order(text: &str, first: &str, second: &str) {
    let start = text
        .find(first)
        .unwrap_or_else(|| panic!("missing {first:?} in:\n{text}"));
    assert!(
        text[start + first.len()..].contains(second),
        "{second:?} must follow {first:?} in:\n{text}"
    );
}

#[test]
fn mozg_equivalence_build() {
    for t3 in [false, true] {
        for (layout, builder) in LAYOUTS {
            let context = format!("{layout} t3={t3}");
            let explicit = fixture(builder, false);
            let explicit_err = stderr(&build(&explicit, "dist", t3));
            assert!(
                !explicit_err.contains("WLT002"),
                "{context}\n{explicit_err}"
            );
            let last = explicit_err.lines().last().unwrap_or_default();
            if layout == "collection" {
                let fallback = "warning[WLT006 operation-fallback]: [mz-orchestrate] using sequential fallback for parallel work (orchestrate → claude-code)";
                assert_eq!(
                    explicit_err
                        .lines()
                        .filter(|line| *line == fallback)
                        .count(),
                    1,
                    "{context}\n{explicit_err}"
                );
                assert_eq!(last, "built 18 file(s) for 2 target(s) → dist", "{context}");
            } else {
                assert!(
                    last.starts_with("built 11 file(s) for 3 target(s)"),
                    "{context}\n{explicit_err}"
                );
            }

            let declared = fixture(builder, true);
            let declared_err = stderr(&build(&declared, "dist", t3));
            assert_eq!(
                tree(&declared.root().join("dist")),
                tree(&explicit.root().join("dist")),
                "{context}"
            );
            assert_eq!(declared_err, explicit_err, "{context}");
        }
    }
}

#[test]
fn mozg_equivalence_preview_lint_tokens() {
    let wlt002 = format!("{WLT002}\n{WLT002_HELP}\n");
    for (layout, builder) in LAYOUTS {
        let (declared_total, explicit_total, probe) = match layout {
            "collection" => (3, 4, "edit"),
            _ => (1, 2, "inspect"),
        };
        let one_wlt007 = |lint: &str| {
            let wlt007: Vec<_> = lint
                .lines()
                .filter(|line| line.contains("WLT007"))
                .collect();
            assert_eq!(wlt007.len(), 1, "{layout}\n{lint}");
            assert!(
                wlt007[0].contains(&format!("({probe})")),
                "{layout}\n{lint}"
            );
        };

        let explicit = fixture(builder, false);
        let explicit_lint = weaft(explicit.root(), &["lint"]);
        assert!(explicit_lint.status.success(), "{}", stderr(&explicit_lint));
        let explicit_lint = stderr(&explicit_lint);
        assert_eq!(explicit_lint.matches(&wlt002).count(), 1, "{explicit_lint}");
        let explicit_summary = format!("0 error(s), {explicit_total} warning(s)");
        assert!(explicit_lint.contains(&explicit_summary), "{explicit_lint}");
        one_wlt007(&explicit_lint);

        let declared = fixture(builder, true);
        for args in [&["preview", "--target", "codex"][..], &["tokens"][..]] {
            let explicit_out = weaft(explicit.root(), args);
            let declared_out = weaft(declared.root(), args);
            assert!(explicit_out.status.success(), "{}", stderr(&explicit_out));
            assert!(declared_out.status.success(), "{}", stderr(&declared_out));
            assert!(!stdout(&explicit_out).is_empty(), "{layout} {args:?}");
            assert_eq!(
                stdout(&declared_out),
                stdout(&explicit_out),
                "{layout} {args:?}"
            );
        }
        let declared_lint = weaft(declared.root(), &["lint"]);
        assert!(declared_lint.status.success(), "{}", stderr(&declared_lint));
        let declared_lint = stderr(&declared_lint);
        let expected = explicit_lint.replace(&wlt002, "").replace(
            &explicit_summary,
            &format!("0 error(s), {declared_total} warning(s)"),
        );
        assert_eq!(declared_lint, expected, "{layout}");
        one_wlt007(&declared_lint);
    }
}

/// The flat Mozg project on the hosts that carry no Claude-specific tool names.
fn assert_flat_t3_layer(declared: bool, t3: bool) {
    let other_ask = "Ask the user to confirm: \"Approve this plan?\" (options: Yes, No).";
    let other_t3 = "Show the plan with `send_to_user` before asking.";
    let flat = fixture(flat_mozg, declared);
    build(&flat, "dist", t3);
    for host in ["codex", "antigravity"] {
        let text = read(&flat, &format!("dist/{host}/.agents/skills/build/SKILL.md"));
        if t3 {
            assert_in_order(&text, other_t3, other_ask);
        } else {
            assert!(text.contains(other_ask), "{host}: {text}");
            assert!(!text.contains("send_to_user"), "{text}");
        }
    }
    assert!(
        read(
            &flat,
            "dist/antigravity/.agents/skills/memory-note/SKILL.md"
        )
        .contains("Record this durable context: the decision")
    );
}

/// The measured Mozg outputs; the explicit run pins the fixture, the declared run the feature.
#[test]
fn mozg_t3_layer() {
    let claude_ask = "Use the `AskUserQuestion` tool to ask the user: \"Approve this plan?\" (options: Yes, No).";
    let other_ask = "Ask the user to confirm: \"Approve this plan?\" (options: Yes, No).";
    let claude_t3 = "Show the plan with `mcp__t3-code__send_to_user` before asking.";
    let other_t3 = "Show the plan with `send_to_user` before asking.";
    for declared in [false, true] {
        for t3 in [false, true] {
            let fx = fixture(mozg, declared);
            build(&fx, "dist", t3);
            let claude_build = read(
                &fx,
                "dist/claude-code/plugins/mz-dev-pipe/skills/build/SKILL.md",
            );
            let codex_build = read(&fx, "dist/codex/plugins/mz-dev-pipe/skills/build/SKILL.md");
            if t3 {
                assert_in_order(&claude_build, claude_t3, claude_ask);
                assert_in_order(&codex_build, other_t3, other_ask);
            } else {
                assert!(claude_build.contains(claude_ask), "{claude_build}");
                assert!(codex_build.contains(other_ask), "{codex_build}");
                for text in [&claude_build, &codex_build] {
                    assert!(!text.contains("send_to_user"), "{text}");
                }
            }
            assert!(
                read(
                    &fx,
                    "dist/claude-code/plugins/mz-memory/skills/memory-note/SKILL.md"
                )
                .contains(
                    "Record this durable context in `.claude/agent-memory/MEMORY.md`: the decision"
                )
            );
            let codex_memory = read(
                &fx,
                "dist/codex/plugins/mz-memory/skills/memory-note/SKILL.md",
            );
            assert!(codex_memory.contains("Record this durable context: the decision"));
            assert!(!codex_memory.contains("agent-memory"), "{codex_memory}");
            for host in ["claude-code", "codex"] {
                let path =
                    format!("dist/{host}/plugins/mz-orchestrate/skills/orchestrate/SKILL.md");
                assert!(read(&fx, &path).contains("Scripts: `plugins/mz-orchestrate/scripts`."));
            }

            assert_flat_t3_layer(declared, t3);
        }
    }
}

/// Checks the fixture, not weaft: the other tests here rely on workflows free of host details.
#[test]
fn mozg_fixture_workflows_name_no_host() {
    for (builder, workflows) in [(mozg as Builder, WORKFLOWS), (flat_mozg, FLAT_WORKFLOWS)] {
        let fx = fixture(builder, true);
        for rel in workflows {
            let source = read(&fx, rel);
            let call = [
                "approve_plan()",
                "parallel(",
                "remember(",
                "Implement the unit.",
            ]
            .into_iter()
            .find(|call| source.contains(call));
            assert!(call.is_some(), "{rel} lost its operation call:\n{source}");
            for word in [
                "import",
                "host.id",
                "params.",
                "t3",
                "claude",
                "codex",
                "antigravity",
            ] {
                assert!(!source.contains(word), "{rel} contains {word:?}:\n{source}");
            }
        }
    }
}

#[test]
fn mozg_determinism() {
    let fx = fixture(mozg, true);
    build(&fx, "a", false);
    build(&fx, "b", false);
    let first = tree(&fx.root().join("a"));
    assert!(!first.is_empty(), "the build wrote no files");
    assert_eq!(first, tree(&fx.root().join("b")));
}

#[test]
fn missing_export_fails_build() {
    let fx = fixture(mozg, true);
    let manifest = read(&fx, "weaft.yaml");
    let renamed = manifest.replace("names: [approve_plan]", "names: [approve]");
    assert_ne!(renamed, manifest);
    fx.write("weaft.yaml", &renamed);
    let out = weaft(fx.root(), &["build", "--out", "dist"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let err = flat_stderr(&out);
    assert!(
        err.contains("template render failed for claude-code"),
        "{err}"
    );
    assert!(
        err.contains("template_imports[1]: `approve` is not exported by `fragments/approvals.j2`"),
        "{err}"
    );
}
