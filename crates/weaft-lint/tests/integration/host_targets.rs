//! Native and emitted Antigravity and Pi discovery through the standalone CLI.

#![allow(clippy::unwrap_used)]

use crate::support::Project;

use serde_json::Value;

const RULE: &str = ".agents/rules/review.md";

const AGENT: &str = ".agents/agents/reviewer.md";

const AGY_SKILL: &str = ".agents/skills/review/SKILL.md";

const PI_SKILL: &str = ".pi/skills/review/SKILL.md";

const PI_AGENT: &str = ".pi/agents/reviewer.md";

const SKILL: &str = "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n";

const BAD_RULE: &str = "---\ntrigger: unsupported\n---\nReview rules.\n";

fn scan(tree: &Project, args: &[&str]) -> Value {
    let output = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .success();
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

fn entry<'a>(result: &'a Value, path: &str) -> &'a Value {
    let matches: Vec<_> = result["files_checked"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["path"] == path)
        .collect();
    assert_eq!(matches.len(), 1, "{path}: {result}");
    matches[0]
}

fn check_trigger(result: &Value) {
    let matches: Vec<_> = result["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["path"] == RULE)
        .collect();
    assert_eq!(matches.len(), 1, "{result}");
    let mismatch = matches[0];
    assert_eq!(mismatch["host"], "antigravity", "{result}");
    assert_eq!(mismatch["rule"], "WLS011", "{result}");
    assert_eq!(
        mismatch["message"],
        "Antigravity rules need a `trigger` of `always_on`, `model_decision`, `glob`, or `manual`",
        "{result}"
    );
}

#[test]
fn antigravity_native_checks_rule_triggers_and_preserves_shared_inventory_kind() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("GEMINI.md", "Project instructions.\n");
    tree.file(RULE, BAD_RULE);
    tree.file(AGY_SKILL, SKILL);
    tree.file(
        AGENT,
        "---\nname: reviewer\ndescription: Reviews files.\nsubagent: true\nmainAgent: false\n---\nReview files.\n",
    );
    let native = scan(&tree, &[]);
    for path in ["GEMINI.md", RULE, AGENT] {
        entry(&native, path);
    }
    assert_eq!(entry(&native, AGY_SKILL)["kind"], "agent-skill");
    check_trigger(&native);

    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = [\"antigravity\"]\n",
    );
    let selected = scan(&tree, &[]);
    assert_eq!(entry(&selected, AGY_SKILL)["kind"], "agent-skill");
    check_trigger(&selected);
}

#[test]
fn antigravity_emitted_checks_canonical_layouts_without_compiler_source() {
    let tree = Project::new();
    tree.file(&format!("out/{RULE}"), BAD_RULE);
    tree.file(&format!("out/{AGY_SKILL}"), SKILL);
    tree.file(
        &format!("out/{AGENT}"),
        "---\nname: reviewer\ndescription: Reviews files.\nsubagent: true\nmainAgent: false\n---\nReview files.\n",
    );
    let emitted = scan(&tree, &["--emitted", "antigravity", "out"]);
    for path in [RULE, AGY_SKILL, AGENT] {
        entry(&emitted, path);
    }
    check_trigger(&emitted);
}

#[test]
fn pi_native_and_emitted_recognize_skills_and_opted_in_agents() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("weaft-lint.toml", "version = 1\nhosts = [\"pi\"]\n");
    for prefix in ["", "out/"] {
        tree.file(&format!("{prefix}{PI_SKILL}"), SKILL);
        tree.file(
            &format!("{prefix}{PI_AGENT}"),
            "---\nname: reviewer\ndescription: Reviews files.\n---\nReview files.\n",
        );
    }
    for args in [&[][..], &["--emitted", "pi", "out"][..]] {
        let result = scan(&tree, args);
        assert_eq!(entry(&result, PI_SKILL)["kind"], "pi-skill", "{result}");
        assert_eq!(entry(&result, PI_AGENT)["kind"], "pi-agent", "{result}");
        assert_eq!(result["summary"]["errors"], 0, "{result}");
    }
}

#[test]
fn pi_discovers_nested_native_agents_and_excludes_chain_files() {
    let tree = Project::new();
    let nested = ".pi/agents/team/reviewer.md";
    let chain = ".pi/agents/example.chain.md";
    for prefix in ["", "out/"] {
        for path in [PI_AGENT, nested, chain] {
            tree.file(&format!("{prefix}{path}"), SKILL);
        }
    }
    let native = scan(&tree, &[]);
    entry(&native, nested);
    assert!(
        !native["files_checked"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["path"].as_str().unwrap().ends_with(".chain.md")),
        "{native}"
    );

    let emitted = scan(&tree, &["--emitted", "pi", "out"]);
    entry(&emitted, PI_AGENT);
    assert_eq!(
        emitted["files_checked"].as_array().unwrap().len(),
        1,
        "{emitted}"
    );
}

#[test]
fn pi_lint_distinguishes_flow_lists_from_supported_tools_and_extension_lists() {
    let tree = Project::new();
    for (path, fields) in [
        (PI_AGENT, "tools: [read]\nextensions: []"),
        (
            ".pi/agents/other.md",
            "tools:\n  - read\nextensions: ''\nsubagentOnlyExtensions:",
        ),
        (".pi/agents/indentless.md", "tools:\n- read"),
    ] {
        tree.file(
            path,
            format!("---\nname: review\ndescription: Review files.\n{fields}\n---\n"),
        );
    }
    let result = scan(&tree, &[]);
    let findings: Vec<_> = result["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| {
            (
                finding["rule"].as_str().unwrap(),
                finding["path"].as_str().unwrap(),
                finding["line"].as_u64().unwrap(),
                finding["message"].as_str().unwrap(),
            )
        })
        .collect();
    let expects = |field: &str| {
        format!(
            "Frontmatter `{field}` expects a comma-separated string, an indented list, or an empty value"
        )
    };
    assert_eq!(
        findings,
        [
            (
                "WLS011",
                ".pi/agents/indentless.md",
                4,
                expects("tools").as_str()
            ),
            ("WLS011", PI_AGENT, 4, expects("tools").as_str()),
            ("WLS011", PI_AGENT, 5, expects("extensions").as_str()),
        ],
        "{result}"
    );
}

#[test]
fn antigravity_checks_rules_named_like_legacy_memory_files() {
    let tree = Project::new();
    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = [\"antigravity\"]\n",
    );
    for (name, kind) in [("AGENTS.md", "agents-md"), ("CLAUDE.md", "claude-memory")] {
        let path = format!(".agents/rules/{name}");
        tree.file(&path, BAD_RULE);
        let result = scan(&tree, &[]);
        assert_eq!(entry(&result, &path)["kind"], kind, "{result}");
        assert!(
            result["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|finding| {
                    finding["path"] == path
                        && finding["host"] == "antigravity"
                        && finding["message"].as_str().unwrap().contains("trigger")
                }),
            "{result}"
        );
    }
}

#[test]
fn pi_does_not_expand_legacy_scans_under_ignored_directories() {
    let tree = Project::new();
    tree.file("weaft-lint.toml", "version = 1\nhosts = [\"codex\"]\n");
    tree.file("AGENTS.md", "Review files.\n");
    tree.file(".pi/vendor/AGENTS.md", "An ignored directory.\n");
    let result = scan(&tree, &[]);
    entry(&result, "AGENTS.md");
    assert_eq!(
        result["files_checked"].as_array().unwrap().len(),
        1,
        "{result}"
    );
}

#[test]
fn external_markerless_antigravity_rules_do_not_expand_legacy_traversal() {
    let tree = Project::new();
    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = [\"codex\", \"antigravity\"]\n",
    );
    let outside = Project::new();
    outside.file(RULE, BAD_RULE);
    outside.file(".agents/rules/vendor/AGENTS.md", "Ignored instructions.\n");
    let input = outside.path().join(".agents/rules");
    let result = scan(&tree, &[input.to_str().unwrap()]);
    let files = result["files_checked"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{result}");
    assert!(
        files[0]["path"].as_str().unwrap().ends_with(RULE),
        "{result}"
    );
}

#[test]
fn pi_detects_list_syntax_the_extension_reads_literally() {
    let tree = Project::new();
    tree.file("weaft-lint.toml", "version = 1\nhosts = [\"pi\"]\n");
    tree.file(PI_AGENT, "---\nname: reviewer\ndescription: Reviews files.\ntools: read # comment\nextensions: |+\n  provider\nsubagentOnlyExtensions: '' # disabled\n---\n");
    tree.file(
        AGENT,
        "---\nname: other\ndescription: Reviews files.\ntools: [read_file]\n---\n",
    );

    let result = scan(&tree, &[]);
    assert_eq!(entry(&result, AGENT)["kind"], "antigravity-agent");
    let findings = result["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 4, "{result}");
    assert!(
        findings
            .iter()
            .all(|finding| finding["rule"] == "WLS011" && finding["host"] == "pi"),
        "{result}"
    );
}
