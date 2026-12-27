use super::*;

const TARGETS: &str = "[claude-code, cursor, agents-md, opencode, codex]";
const CHOSEN: &str = "plugins/chosen/skills/chosen/SKILL.md";
const OTHER: &str = "plugins/other/skills/authored-other/SKILL.md";
const LEGACY_ROOT: &str = "${CLAUDE_SKILL_DIR}/scripts/check.sh";

const PROSE: &str = r#"Run `bash "${CLAUDE_SKILL_DIR}/scripts/check.sh"`.
Read [the guide](./references/guide.md).
Read [the checklist][checklist].

[checklist]: ./references/checklist.md

{% if host.id == 'claude-code' %}Read [Claude notes](./references/claude.md).{% endif %}

> Run `${CLAUDE_SKILL_DIR}/scripts/quoted.sh`.

~~~bash
bash "${CLAUDE_SKILL_DIR}/scripts/fenced.sh"
~~~

Read [the website](https://example.com) and [the section](#notes).
Skip `${CLAUDE_SKILL_DIR}/...` and `${CLAUDE_SKILL_DIR}/$file`.

## Examples

Run `${CLAUDE_SKILL_DIR}/scripts/example.sh` and read [example](./references/example.md).
"#;

fn manifest(lint: &str) -> String {
    format!(
        "{ROOT}{}{lint}",
        COLLECTION.replace("[claude-code]", TARGETS)
    )
}

fn paths(log: &str) -> Vec<&str> {
    log.lines()
        .filter(|line| line.contains("[WLX006 "))
        .collect()
}

#[test]
fn rendered_skill_paths_report_unsupported_roots_and_inline_companions() {
    let project = collection();
    project.write("weaft.yaml", manifest(""));
    project.skill(CHOSEN, "chosen", "{% include 'fragments/skill-paths.md' %}");
    project.write("fragments/skill-paths.md", PROSE);
    for file in [
        "scripts/check.sh",
        "references/guide.md",
        "references/checklist.md",
        "references/claude.md",
    ] {
        project.write(
            &format!("plugins/chosen/skills/chosen/{file}"),
            "Content.\n",
        );
    }
    project.skill(OTHER, "other", "Read `${CLAUDE_SKILL_DIR}/other.md`.");

    let lint = project
        .cmd("lint")
        .args(["--plugin", "chosen", "--strict", "--strict-migration"])
        .assert()
        .success();
    let log = stderr(lint.get_output());
    let findings = paths(log);
    let mut expected = vec![];
    for host in ["agents-md", "cursor", "opencode", "codex"] {
        expected.push((host, LEGACY_ROOT));
    }
    for host in ["agents-md", "cursor", "opencode"] {
        for path in ["./references/guide.md", "./references/checklist.md"] {
            expected.push((host, path));
        }
    }
    assert_eq!(findings.len(), expected.len(), "{log}");
    for (host, path) in expected {
        let hits: Vec<_> = findings
            .iter()
            .filter(|line| line.contains(&format!("→ {host}")) && line.contains(path))
            .collect();
        assert_eq!(hits.len(), 1, "{log}");
        assert!(hits[0].starts_with("warning["), "{log}");
        if path == LEGACY_ROOT || host == "opencode" {
            assert!(hits[0].contains(CHOSEN), "{log}");
        }
    }
    project
        .cmd("build")
        .args(["--target", "claude-code", "--plugin", "chosen"])
        .assert()
        .success();
    let installed = "out/claude-code/plugins/chosen/skills/chosen";
    let skill = project.read(&format!("{installed}/SKILL.md"));
    assert!(String::from_utf8_lossy(&skill).contains(LEGACY_ROOT));
    for file in ["scripts/check.sh", "references/guide.md"] {
        assert!(project.exists(&format!("{installed}/{file}")));
    }
}

#[test]
fn unsupported_runtime_root_uses_lint_rule_levels_and_artifact_allowances() {
    let project = collection();
    let body = "Run `bash \"${CLAUDE_SKILL_DIR}/scripts/verify before publish.sh\"`.";
    project.skill(CHOSEN, "chosen", body);
    project.write("weaft.yaml", manifest("lint: {rules: {WLX006: error}}\n"));
    let lint = project.cmd("lint").assert().code(1);
    let log = stderr(lint.get_output());
    let findings = paths(log);
    assert_eq!(findings.len(), 5, "{log}");
    assert!(
        findings.iter().all(|line| line.starts_with("error[")),
        "{log}"
    );
    assert!(
        findings
            .iter()
            .all(|line| line.contains("verify before publish.sh")),
        "{log}"
    );

    project.write(
        "weaft.yaml",
        manifest("lint: {rules: {WLX006: error}, allow: {WLX006: ['skill:chosen']}}\n"),
    );
    let lint = project.cmd("lint").assert().success();
    assert!(paths(stderr(lint.get_output())).is_empty(), "{lint:?}");
}

#[test]
fn rendered_runtime_root_findings_keep_each_folded_skill_source() {
    let project = collection();
    project.write("weaft.yaml", manifest(""));
    let body = "Read `${CLAUDE_PLUGIN_ROOT}/references/review.md`.";
    project.skill(CHOSEN, "chosen", body);
    project.skill(OTHER, "other", body);
    for plugin in ["chosen", "other"] {
        project.write(
            &format!("plugins/{plugin}/references/review.md"),
            "Review.\n",
        );
    }

    let lint = project.cmd("lint").assert().success();
    let log = stderr(lint.get_output());
    let findings = paths(log);
    assert_eq!(findings.len(), 8, "{log}");
    for host in ["agents-md", "cursor", "opencode", "codex"] {
        for source in [CHOSEN, OTHER] {
            let hits = findings
                .iter()
                .filter(|line| line.contains(&format!("→ {host}")) && line.contains(source))
                .count();
            assert_eq!(hits, 1, "{log}");
        }
    }
}
