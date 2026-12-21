//! Environment selection and diagnostic isolation in the public lint command.

#[expect(dead_code, reason = "this suite only uses collection helpers")]
mod shared_resources_support;
#[expect(dead_code, reason = "this suite only uses the scratch fixture")]
mod zip_support;

use shared_resources_support::{Project, rule_lines, stderr};
use std::fs;

fn lint(project: &Project, args: &[&str], code: i32) -> String {
    let out = project.run("lint", args);
    let log = stderr(&out);
    assert_eq!(out.status.code(), Some(code), "{args:?}: {log}");
    log
}

fn project() -> Project {
    let project = Project::new(
        "claude-code, codex",
        "shared_resources: [{from: resources/common, plugins: [alpha, beta]}]\n",
    );
    let manifest = fs::read_to_string(project.path().join("weaft.yaml")).unwrap();
    project.write(
        "weaft.yaml",
        manifest.replace(
            "parameters:\n",
            "parameters:\n  deep: {type: bool, default: true}\n",
        ),
    );
    project.plugin("alpha", true, "");
    project.plugin(
        "beta",
        true,
        "parameters:\n  depth: {type: int, default: 1}\n",
    );
    project.write(
        "resources/common/host-t3.md",
        "---\nwhen: params.t3\n---\nSee [the notes](missing.md).\n",
    );
    project.write(
        "plugins/alpha/shared/guide.md",
        "Read [the helper](absent.md).\n",
    );
    project.write(
        "plugins/alpha/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Reviews files.\ntargets:\n  codex:\n    when:\n      t3: {model_reasoning_effort: high}\n      deep: {model_reasoning_effort: low}\n---\nReview files.\n",
    );
    project
}

#[test]
fn environments_select_conditions_and_overrides() {
    let project = project();
    for args in [&[][..], &["--param", "t3=false"]] {
        let log = lint(&project, args, 0);
        assert!(!log.contains("missing.md"), "{log}");
        assert!(rule_lines(&log, "WLC016").is_empty(), "{log}");
    }
    let log = lint(&project, &["--param", "t3=true"], 1);
    assert!(
        rule_lines(&log, "WLC016")
            .iter()
            .any(|l| l.contains("t3") && l.contains("deep")),
        "{log}"
    );
    for recipient in ["[alpha]", "[beta]"] {
        assert!(
            rule_lines(&log, "WLX006").iter().any(|l| {
                l.contains("missing.md")
                    && l.contains("resources/common/host-t3.md")
                    && l.contains(recipient)
            }),
            "{recipient}: {log}"
        );
    }
    let log = lint(
        &project,
        &["--param", "t3=true", "--param", "deep=false"],
        0,
    );
    assert!(rule_lines(&log, "WLC016").is_empty(), "{log}");
    assert!(log.contains("resources/common/host-t3.md"), "{log}");
}

#[test]
fn conditional_duplicate_follows_the_environment() {
    let project = project();
    project.write(
        "plugins/alpha/skills/dup-a.md",
        "---\nname: dup\ndescription: Duplicate skill.\nwhen: params.t3\n---\nGuarded.\n",
    );
    project.write(
        "plugins/alpha/skills/dup-b.md",
        "---\nname: dup\ndescription: Duplicate skill.\n---\nAlways enabled.\n",
    );
    let normal = lint(&project, &[], 0);
    for code in ["WLX001", "WLP015"] {
        assert!(rule_lines(&normal, code).is_empty(), "{normal}");
    }
    let active = lint(
        &project,
        &["--param", "t3=true", "--param", "deep=false"],
        1,
    );
    for code in ["WLX001", "WLP015"] {
        assert!(
            rule_lines(&active, code).iter().any(|l| l.contains("dup")),
            "{active}"
        );
    }
}

#[test]
fn malformed_and_undeclared_overrides_match_build() {
    let project = project();
    let bad = lint(&project, &["--param", "t3"], 1);
    assert!(bad.contains("invalid --param `t3`"), "{bad}");
    let result = project.run(
        "build",
        &[
            "--target",
            "claude-code",
            "--param",
            "flavor=x",
            "--out",
            "out",
        ],
    );
    assert!(result.status.success(), "{}", stderr(&result));
    lint(&project, &["--param", "flavor=x"], 0);
}

#[test]
fn ill_typed_project_parameter_keeps_independent_findings() {
    let project = project();
    project.write(
        "plugins/alpha/agents/odd.md",
        "---\nname: Odd Name\ndescription: Unusual name.\n---\nReview.\n",
    );
    project.write(
        "plugins/alpha/skills/entry/SKILL.md",
        "---\nname: entry\ndescription: Entry skill.\nmetadata: first\n'metadata': second\n---\nEntry.\n",
    );
    project.write(
        "plugins/alpha/skills/guarded.md",
        "---\nname: guarded\ndescription: Guarded skill.\nwhen: \"params['t3']\"\n---\nGuarded.\n",
    );
    let log = lint(&project, &["--param", "t3=maybe"], 1);
    let errors = rule_lines(&log, "WLT001");
    assert_eq!(errors.len(), 1, "{log}");
    assert!(
        errors[0].contains("parameter `t3`") && errors[0].contains("maybe"),
        "{log}"
    );
    assert!(!rule_lines(&log, "WLS002").is_empty(), "{log}");
    assert!(!rule_lines(&log, "WLS010").is_empty(), "{log}");
    assert!(rule_lines(&log, "WLX006").is_empty(), "{log}");

    project.write(
        "plugins/alpha/skills/independent.md",
        "---\nname: independent\ndescription: Independent guard.\nwhen: 'params.deep | no_such_filter'\n---\nBody.\n",
    );
    let log = lint(&project, &["--param", "t3=maybe"], 1);
    assert!(
        rule_lines(&log, "WLT001")
            .iter()
            .any(|l| l.contains("independent.md") && l.contains("no_such_filter")),
        "{log}"
    );
}

#[test]
fn ill_typed_plugin_parameter_isolated_to_its_plugin() {
    let project = project();
    let log = lint(&project, &["--param", "depth=deep"], 1);
    let parameter_errors: Vec<_> = rule_lines(&log, "WLT001")
        .into_iter()
        .filter(|l| l.contains("parameter `depth`"))
        .collect();
    assert!(!parameter_errors.is_empty(), "{log}");
    assert!(
        parameter_errors.iter().all(|l| l.contains("[beta]")),
        "{log}"
    );
    assert!(
        rule_lines(&log, "WLX006").iter().any(|l| {
            l.contains("[alpha]")
                && l.contains("plugins/alpha/shared/guide.md")
                && l.contains("absent.md")
        }),
        "{log}"
    );
    let log = lint(&project, &["--plugin", "alpha", "--param", "depth=deep"], 0);
    assert!(
        rule_lines(&log, "WLT001")
            .iter()
            .all(|line| !line.contains("parameter `depth`")),
        "{log}"
    );
}

#[test]
fn filtered_lint_keeps_shared_and_local_reservations_in_both_environments() {
    for (local, shared) in [
        ("notes.md", "notes.md"),
        ("Notes.md", "notes.md"),
        ("notes.md", "notes.md/child.md"),
    ] {
        let project = Project::new(
            "claude-code",
            "shared_resources: [{from: resources/common, plugins: [p]}]\n",
        );
        for owner in ["p", "q"] {
            project.plugin(owner, true, "");
        }
        project.write(
            &format!("plugins/p/shared/{local}"),
            "---\nwhen: params.t3\n---\nLocal file.\n",
        );
        project.write(
            &format!("resources/common/{shared}"),
            "---\nwhen: not params.t3\n---\nShared file.\n",
        );
        for value in ["t3=false", "t3=true"] {
            for filter in [&[][..], &["--plugin", "p"], &["--plugin", "q"]] {
                let mut args = vec!["--param", value];
                args.extend_from_slice(filter);
                let log = lint(&project, &args, 0);
                assert!(
                    rule_lines(&log, "WLP015").is_empty() && rule_lines(&log, "WLP002").is_empty(),
                    "{local} vs {shared}, {args:?}: {log}"
                );
            }
        }
    }
}

#[test]
fn render_failures_from_two_consumers_both_report() {
    let project = project();
    project.write("resources/common/broken.md", "{{ undefined_value }}\n");
    let log = lint(&project, &[], 1);
    for host in ["claude-code", "codex"] {
        let errors: Vec<_> = rule_lines(&log, "WLT001")
            .into_iter()
            .filter(|l| l.contains("resources/common/broken.md") && l.contains(host))
            .collect();
        assert_eq!(errors.len(), 2, "{host}: {log}");
        for recipient in ["[alpha]", "[beta]"] {
            assert!(
                errors.iter().any(|l| l.contains(recipient)),
                "{recipient}: {log}"
            );
        }
    }
}
