//! Lint scope for project-wide `template_imports` (ADR-0043).

#[expect(dead_code, reason = "this suite uses only part of the shared fixture")]
mod template_imports_support;

use template_imports_support::{Fixture, stderr, weaft};

const T3: &str = "parameters: {t3: {type: bool, default: false}}\n";

fn project(fx: &Fixture, hosts: &str, tail: &str) {
    fx.write(
        "weaft.yaml",
        &format!("name: d\nversion: 0.1.0\ntargets: {{supported: [{hosts}]}}\n{tail}"),
    );
}

fn skill(fx: &Fixture, name: &str, body: &str) {
    fx.write(
        &format!("skills/{name}/SKILL.md"),
        &format!("---\nname: {name}\ndescription: d\n---\n{body}"),
    );
}

fn count(text: &str, needle: &str) -> usize {
    text.lines().filter(|line| line.contains(needle)).count()
}

fn declaration(from: &str, names: &str) -> String {
    format!("template_imports:\n  - {{from: {from}, names: [{names}]}}\n")
}

#[test]
fn wlt002_counts_declared_closure() {
    let unused = "parameter `t3` is declared but never referenced";
    for declared in [false, true] {
        let fx = Fixture::new();
        let tail = if declared {
            declaration("fragments/approvals.j2", "approve_plan")
        } else {
            String::new()
        };
        project(&fx, "claude-code", &format!("{T3}{tail}"));
        fx.write(
            "fragments/inner.j2",
            "{% macro t3_line() %}{% if params.t3 %}T3{% endif %}{% endmacro %}",
        );
        fx.write(
            "fragments/approvals.j2",
            "{% from \"fragments/inner.j2\" import t3_line %}{% macro approve_plan() %}{{ t3_line() }}ok{% endmacro %}",
        );
        skill(&fx, "s", "Plain.");
        let out = weaft(fx.root(), &["lint"]);
        let err = stderr(&out);
        assert!(out.status.success(), "{err}");
        assert_eq!(count(&err, unused), usize::from(!declared), "{err}");
    }
}

/// A declared fragment that ignores the parameter must leave WLT002 in place.
#[test]
fn wlt002_kept_when_declared_closure_ignores_parameter() {
    for declared in [false, true] {
        let fx = Fixture::new();
        let tail = if declared {
            declaration("fragments/approvals.j2", "approve_plan")
        } else {
            String::new()
        };
        project(&fx, "claude-code", &format!("{T3}{tail}"));
        fx.write(
            "fragments/approvals.j2",
            "{% macro approve_plan() %}ok{% endmacro %}",
        );
        skill(&fx, "s", "Plain.");
        let out = weaft(fx.root(), &["lint"]);
        let err = stderr(&out);
        assert!(out.status.success(), "declared={declared}\n{err}");
        assert_eq!(
            count(&err, "parameter `t3` is declared but never referenced"),
            1,
            "declared={declared}\n{err}"
        );
    }
}

#[test]
fn declared_fragment_reaches_companion() {
    // The explicit import pins the expected lines to the f687643 binary.
    for declared in [false, true] {
        let fx = Fixture::new();
        let (tail, body) = if declared {
            (declaration("fragments/g.j2", "gate"), "Body {{ gate() }}")
        } else {
            (
                String::new(),
                "{% from \"fragments/g.j2\" import gate %}Body {{ gate() }}",
            )
        };
        project(&fx, "claude-code", &format!("{T3}{tail}"));
        fx.write(
            "fragments/g.j2",
            "{% macro gate() %}{% if params.t3 %}{% include \"phases/gate.md\" %}{% endif %}{% endmacro %}{% macro dyn(n) %}{% include n %}{% endmacro %}",
        );
        skill(&fx, "s", body);
        fx.write("skills/s/phases/gate.md", "Gate");

        let lint = weaft(fx.root(), &["lint"]);
        let err = stderr(&lint);
        for expected in [
            "warning[WLT004 dynamic-include]: skill `s`: dynamic template tag `include n` in `fragments/g.j2` cannot determine which companion to withhold (s → claude-code)",
            "warning[WLT005 conditional-include]: skill `s`: companion `phases/gate.md` is only included conditionally and will not ship (s → claude-code)",
        ] {
            assert!(
                err.lines().any(|line| line == expected),
                "declared={declared}\n{expected}\n{err}"
            );
        }

        let build = weaft(fx.root(), &["build", "--out", "dist"]);
        assert!(
            build.status.success(),
            "declared={declared}\n{}",
            stderr(&build)
        );
        let skill_dir = fx.root().join("dist/claude-code/skills/s");
        assert!(skill_dir.join("SKILL.md").is_file());
        assert!(
            !skill_dir.join("phases/gate.md").exists(),
            "declared={declared}"
        );
    }
}

#[test]
fn ask_lints_unchanged() {
    let choose = "{{ choose(\"q\", options=[\"a\",\"b\"]) }}";
    let explicit_choose = format!("{{%- from \"weaft/ops.j2\" import choose -%}}{{# #}}{choose}");
    for declared in [false, true] {
        for (body, ask_findings) in [
            ("{{ ask(\"q\") }}".to_owned(), 1),
            (
                if declared {
                    choose.to_owned()
                } else {
                    explicit_choose.clone()
                },
                0,
            ),
        ] {
            let fx = Fixture::new();
            let tail = if declared {
                declaration("weaft/ops.j2", "choose")
            } else {
                String::new()
            };
            project(&fx, "claude-code, antigravity", &tail);
            skill(&fx, "s", &body);
            fx.write(
                "agents/a.md",
                &format!(
                    "---\nname: a\ndescription: d\ntargets: {{supported: [claude-code]}}\n---\n{body}"
                ),
            );
            let out = weaft(fx.root(), &["lint"]);
            let err = stderr(&out);
            let context = format!("declared={declared} body={body}\n{err}");
            assert!(
                !err.contains("error["),
                "the lint must not fail to render: {context}"
            );
            assert_eq!(count(&err, "[WLC006 "), ask_findings, "{context}");
            assert_eq!(count(&err, "[WLC007 "), ask_findings, "{context}");
            if ask_findings == 1 {
                let unsupported = err.lines().find(|line| line.contains("[WLC006 ")).unwrap();
                assert!(unsupported.contains("antigravity"), "{context}");
            }
        }
    }
}

#[test]
fn wlt006_preserved() {
    let call = "{% call parallel(fallback=\"sequential\") %}A{% endcall %}";
    for declared in [false, true] {
        let fx = Fixture::new();
        if declared {
            project(&fx, "claude-code", &declaration("weaft/ops.j2", "parallel"));
            skill(&fx, "s", call);
        } else {
            project(&fx, "claude-code", "");
            skill(
                &fx,
                "s",
                &format!("{{%- from \"weaft/ops.j2\" import parallel -%}}{{# #}}{call}"),
            );
        }
        let out = weaft(fx.root(), &["lint"]);
        let err = stderr(&out);
        assert!(out.status.success(), "declared={declared}\n{err}");
        assert_eq!(
            count(&err, "using sequential fallback for parallel work"),
            1,
            "declared={declared}\n{err}"
        );
    }
}
