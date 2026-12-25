//! Antigravity package evidence in the standalone and embedded linter.

use crate::support::Project;

use serde_json::{Value, json};

use weaft_hosts::rules::{WLH002, WLH003, WLS011};

use weaft_lint::{AssetEvidence, CompiledFile, CompilerInput, Finding, lint_compiled};

const SCHEMA_MANIFEST: &str = include_str!("../fixtures/antigravity_packages/manifest.json");

const PATH_MANIFEST: &str = r#"{"name":"review","version":"1.0.0"}"#;

const PROMPT: &str = "---\nname: review\ndescription: Reviews files.\n---\nReview the files.\n";

const FLAT_AGENT: &str = "agents/review.md";

const NESTED_AGENT: &str = "agents/review/agent.md";

const SKILL: &str = "skills/review/SKILL.md";

const VENDOR: &str = ".antigravity-plugin/plugin.json";

const BARE: &str = "plugin.json";

const ROOT_HOOK: &str = "plugins/review/hooks.json";

const HOOKS: &str = include_str!("../fixtures/antigravity_packages/hooks.json");

const EMBEDDED_SKILL: &str = "plugins/review/skills/example/SKILL.md";

const NONEXEC: &str = "plugins/review/scripts/nonexec.sh";

const MISSING: &str = "plugins/review/scripts/missing.sh";

const HOOK_SCRIPTS: [(&str, bool); 3] = [
    ("plugins/review/scripts/executable.sh", true),
    (NONEXEC, false),
    ("plugins/review/scripts/interpreted.sh", false),
];

fn repo() -> Project {
    let tree = Project::new();
    tree.git_dir(".");
    tree
}

fn scan(tree: &Project, args: &[&str]) -> Value {
    let result = tree
        .cmd()
        .args(["--format", "json", "--allow-empty"])
        .args(args)
        .assert()
        .success();
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

#[test]
fn native_antigravity_manifests_discover_package_components() {
    for (manifest, data) in [(VENDOR, PATH_MANIFEST), (BARE, SCHEMA_MANIFEST)] {
        let tree = repo();
        tree.file(manifest, data);
        for path in [FLAT_AGENT, NESTED_AGENT, SKILL] {
            tree.file(path, PROMPT);
        }
        tree.file("hooks.json", "{}");
        tree.file("hooks/hooks.json", "{}");
        tree.file("agents/review/details.md", PROMPT);
        tree.file("skills/review/plugin.json", SCHEMA_MANIFEST);

        let report = scan(&tree, &[]);
        let mut expected = [
            (manifest, "plugin-manifest"),
            (FLAT_AGENT, "antigravity-agent"),
            (NESTED_AGENT, "antigravity-agent"),
            ("hooks.json", "hook-config"),
            (SKILL, "agent-skill"),
        ];
        expected.sort_unstable();
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(path, kind)| json!({"path": path, "kind": kind}))
            .collect();
        assert_eq!(
            report["files_checked"],
            json!(expected),
            "{manifest}: {report}"
        );
    }
}

#[test]
fn native_bare_child_package_survives_an_outer_package() {
    for root in ["plugins/child", "skills/child"] {
        assert_independent_child_package(root);
    }
}

fn assert_independent_child_package(root: &str) {
    let tree = repo();
    let manifest = format!("{root}/{BARE}");
    let agent = format!("{root}/{FLAT_AGENT}");
    let hook = format!("{root}/hooks.json");
    tree.file(VENDOR, PATH_MANIFEST);
    tree.file(&manifest, SCHEMA_MANIFEST);
    tree.file(&agent, "---\nname: review\n---\nReview the files.\n");
    tree.file(
        &hook,
        r#"{"review":{"SessionStart":[{"type":"command","command":"./scripts/missing.sh"}]}}"#,
    );

    let report = scan(&tree, &[]);
    assert_eq!(
        report["files_checked"],
        json!([
            {"path": VENDOR, "kind": "plugin-manifest"},
            {"path": agent, "kind": "antigravity-agent"},
            {"path": hook, "kind": "hook-config"},
            {"path": manifest, "kind": "plugin-manifest"}
        ]),
        "{report}"
    );
    for (path, rule) in [(agent.as_str(), "WLS011"), (hook.as_str(), "WLH002")] {
        for report in [&report, &scan(&tree, &[VENDOR, path])] {
            let matching = report["findings"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| {
                    item["path"] == path && item["rule"] == rule && item["host"] == "antigravity"
                })
                .count();
            assert_eq!(matching, 1, "{path}: {report}");
        }
    }
}

#[test]
fn nested_bare_package_uses_its_own_checkout_evidence() {
    let tree = repo();
    let checkout = "skills/review/checkout";
    let manifest = "skills/review/checkout/plugin.json";
    tree.file(VENDOR, PATH_MANIFEST);
    tree.file(SKILL, PROMPT);
    tree.git_file(checkout);
    tree.file(manifest, SCHEMA_MANIFEST);

    let selected = scan(&tree, &[VENDOR, checkout]);
    assert_eq!(
        selected["files_checked"],
        json!([
            {"path": VENDOR, "kind": "prompt"},
            {"path": manifest, "kind": "plugin-manifest"}
        ]),
        "{selected}"
    );
    let outer = scan(&tree, &[]);
    assert_eq!(
        outer["files_checked"],
        json!([
            {"path": VENDOR, "kind": "plugin-manifest"},
            {"path": SKILL, "kind": "agent-skill"}
        ]),
        "{outer}"
    );
}

#[test]
fn selected_nested_hook_uses_its_own_package() {
    let tree = repo();
    let checkout = "plugins/checkout";
    let manifest = "plugins/checkout/.antigravity-plugin/plugin.json";
    let hook = "plugins/checkout/hooks.json";
    tree.git_dir(checkout);
    tree.file(manifest, PATH_MANIFEST);
    tree.file(
        hook,
        r#"{"review":{"SessionStart":[{"type":"command","command":"./scripts/missing.sh"}]}}"#,
    );

    for (input, kind) in [(checkout, "hook-config"), (hook, "prompt")] {
        let report = scan(&tree, &[input]);
        assert!(
            report["files_checked"]
                .as_array()
                .unwrap()
                .contains(&json!({"path": hook, "kind": kind})),
            "{report}"
        );
        let matching: Vec<_> = report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["rule"] == "WLH002" && item["path"] == hook)
            .collect();
        assert_eq!(matching.len(), 1, "{report}");
        assert_eq!(matching[0]["host"], "antigravity");
        assert!(
            matching[0]["message"]
                .as_str()
                .unwrap()
                .contains("plugins/checkout/scripts/missing.sh"),
            "{report}"
        );
    }
    assert_eq!(scan(&tree, &[])["files_checked"], json!([]));
}

#[test]
fn outer_package_evidence_does_not_cross_into_a_selected_checkout() {
    let tree = repo();
    let checkout = "agents/checkout";
    let index = ".claude-plugin/marketplace.json";
    tree.file(VENDOR, PATH_MANIFEST);
    tree.file(
        index,
        r#"{"name":"review","plugins":[{"name":"checkout","source":"./agents/checkout"}]}"#,
    );
    tree.git_dir(checkout);
    tree.file("agents/checkout/agent.md", PROMPT);
    tree.file("agents/checkout/hooks/hooks.json", "{}");

    let report = scan(&tree, &[checkout, VENDOR, index]);
    assert_eq!(
        report["files_checked"],
        json!([
            {"path": VENDOR, "kind": "prompt"},
            {"path": index, "kind": "prompt"}
        ]),
        "{report}"
    );
}

#[cfg(unix)]
#[test]
fn linked_antigravity_manifest_needs_evidence_in_the_owning_checkout() {
    for (target, is_local) in [
        ("payload/manifest.json", true),
        ("nested/manifest.json", false),
    ] {
        let tree = repo();
        tree.git_file("nested");
        tree.file(target, SCHEMA_MANIFEST);
        tree.symlink(BARE, target);
        tree.file(FLAT_AGENT, "---\nname: review\n---\nReview the files.\n");

        let expected = if is_local {
            json!([
                {"path": FLAT_AGENT, "kind": "antigravity-agent"},
                {"path": BARE, "kind": "plugin-manifest"}
            ])
        } else {
            json!([])
        };
        let report = scan(&tree, &[]);
        assert_eq!(report["files_checked"], expected, "{target}: {report}");
        let selected = scan(&tree, &[FLAT_AGENT]);
        assert_eq!(
            selected["files_checked"],
            json!([{"path": FLAT_AGENT, "kind": "prompt"}]),
            "{target}: {selected}"
        );
        assert_eq!(
            selected["findings"].as_array().unwrap().iter().any(|item| {
                item["path"] == FLAT_AGENT
                    && item["rule"] == "WLS011"
                    && item["host"] == "antigravity"
            }),
            is_local,
            "{target}: {selected}"
        );
    }
}

#[cfg(unix)]
#[test]
fn linked_antigravity_skill_marker_needs_evidence_in_the_owning_checkout() {
    let manifest = "skills/review/plugin.json";
    let agent = "skills/review/agents/review.md";
    for (target, is_skill) in [
        (Some("payload/SKILL.md"), true),
        (None, false),
        (Some("nested/SKILL.md"), false),
    ] {
        let tree = repo();
        tree.git_dir("nested");
        tree.file(VENDOR, PATH_MANIFEST);
        tree.file(manifest, SCHEMA_MANIFEST);
        tree.file(agent, PROMPT);
        if let Some(target) = target {
            tree.file(target, PROMPT);
            tree.symlink(SKILL, target);
        }

        let report = scan(&tree, &[]);
        let files = report["files_checked"].as_array().unwrap();
        assert_eq!(
            files.contains(&json!({"path": manifest, "kind": "plugin-manifest"})),
            !is_skill,
            "{target:?}: {report}"
        );
        assert_eq!(
            files.contains(&json!({"path": agent, "kind": "antigravity-agent"})),
            !is_skill,
            "{target:?}: {report}"
        );
    }
}

#[test]
fn native_shared_memory_uses_the_claude_subagent_schema() {
    let tree = repo();
    let agent = "agents/CLAUDE.md";
    tree.file(VENDOR, PATH_MANIFEST);
    tree.file(".claude-plugin/plugin.json", PATH_MANIFEST);
    tree.file(
        agent,
        "---\nname: review\nreadonly: true\npermissionMode: unknown\n---\nReview the files.\n",
    );

    for args in [&[][..], &[agent][..]] {
        let result = tree
            .cmd()
            .args(["--format", "json"])
            .args(args)
            .assert()
            .code(1);
        let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
        assert!(
            report["files_checked"]
                .as_array()
                .unwrap()
                .contains(&json!({"path": agent, "kind": "claude-memory"})),
            "{report}"
        );
        let mut rules: Vec<_> = report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["path"] == agent && item["host"] == "claude-code")
            .map(|item| item["rule"].as_str().unwrap())
            .filter(|rule| ["WLC008", "WLS006", "WLS008"].contains(rule))
            .collect();
        rules.sort_unstable();
        assert_eq!(rules, ["WLC008", "WLS006", "WLS008"], "{report}");
    }
}

#[test]
fn antigravity_only_walk_reports_malformed_shared_agent_yaml() {
    let tree = repo();
    let agent = ".pi/agents/review.md";
    tree.file("weaft-lint.toml", "version = 1\nhosts = ['antigravity']\n");
    tree.file(".pi/.antigravity-plugin/plugin.json", PATH_MANIFEST);
    tree.file(
        agent,
        "---\nname: review\ndescription: @invalid\n---\nReview the files.\n",
    );

    for (args, kind, rule, host) in [
        (&[][..], "pi-agent", "WLS004", json!("antigravity")),
        (&[agent][..], "prompt", "WLM001", Value::Null),
    ] {
        let report = scan(&tree, args);
        assert!(
            report["files_checked"]
                .as_array()
                .unwrap()
                .contains(&json!({"path": agent, "kind": kind})),
            "{report}"
        );
        let findings = report["findings"].as_array().unwrap();
        assert_eq!(findings.len(), 1, "{report}");
        assert_eq!(findings[0]["path"], agent);
        assert_eq!(findings[0]["rule"], rule);
        assert_eq!(findings[0]["severity"], "warning");
        assert_eq!(findings[0]["host"], host);
    }
}

#[test]
fn other_alternate_readers_keep_their_malformed_yaml_selection() {
    let tree = repo();
    let agent = ".pi/agents/review.md";
    for vendor in [".antigravity-plugin", ".claude-plugin", ".cursor-plugin"] {
        tree.file(&format!(".pi/{vendor}/plugin.json"), PATH_MANIFEST);
    }
    tree.file(
        agent,
        "---\nname: review\ndescription: @invalid\n---\nReview the files.\n",
    );

    let results: Vec<_> = ["cursor", "claude-code"]
        .into_iter()
        .map(|host| {
            tree.file(
                "weaft-lint.toml",
                format!("version = 1\nhosts = [{host:?}]\n"),
            );
            let result = tree.cmd().args(["--format", "json", "--strict"]).assert();
            let output = result.get_output();
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert!(
                report["files_checked"]
                    .as_array()
                    .unwrap()
                    .contains(&json!({"path": agent, "kind": "pi-agent"})),
                "{host}: {report}"
            );
            let yaml_hosts: Vec<_> = report["findings"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| item["rule"] == "WLS004" && item["path"] == agent)
                .map(|item| item["host"].clone())
                .collect();
            (host, output.status.code(), yaml_hosts)
        })
        .collect();
    assert_eq!(
        results,
        [
            ("cursor", Some(1), vec![json!("cursor")]),
            ("claude-code", Some(0), vec![])
        ]
    );
}

#[test]
fn native_antigravity_agents_keep_their_overlapping_inventory_kinds() {
    let tree = repo();
    tree.file(VENDOR, PATH_MANIFEST);
    tree.file(&format!(".pi/{VENDOR}"), PATH_MANIFEST);
    let shared = ".pi/agents/AGENTS.override.md";
    let paths = [
        ("agents/AGENTS.md", "agents-md", "agents-md"),
        (
            "agents/AGENTS.override.md",
            "agents-override",
            "agents-override",
        ),
        ("agents/CLAUDE.md", "claude-memory", "claude-memory"),
        ("agents/GEMINI.md", "antigravity-memory", "prompt"),
        (FLAT_AGENT, "antigravity-agent", "prompt"),
        (shared, "agents-override", "agents-override"),
    ];
    let invalid = "---\nname: review\nmodel: false\n---\nReview the files.\n";
    for (path, _, _) in paths {
        tree.file(path, invalid);
    }
    tree.file("GEMINI.md", invalid);

    let report = scan(&tree, &[]);
    let files = report["files_checked"].as_array().unwrap();
    let check = |report: &Value, path, host, expected_fields: &[&str]| {
        let fields: Vec<_> = report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["path"] == path && item["host"] == host && item["rule"] == "WLS011")
            .map(|item| item["message"].as_str().unwrap().split('`').nth(1).unwrap())
            .collect();
        assert_eq!(fields, expected_fields, "{path}: {report}");
    };
    for (path, native_kind, direct_kind) in paths {
        assert!(
            files.contains(&json!({"path": path, "kind": native_kind})),
            "{report}"
        );
        check(&report, path, "antigravity", &["description", "model"]);
        let direct = scan(&tree, &[path]);
        assert_eq!(
            direct["files_checked"],
            json!([{"path": path, "kind": direct_kind}]),
            "{direct}"
        );
        check(&direct, path, "antigravity", &["description", "model"]);
        if path == shared {
            check(&report, path, "pi", &["description", "model"]);
            check(&direct, path, "pi", &["description", "model"]);
        }
    }
    check(&report, "GEMINI.md", "antigravity", &[]);
}

#[test]
fn native_bare_manifests_require_the_exact_schema_and_a_package_root() {
    let tree = repo();
    for (root, manifest) in [
        ("missing-schema", PATH_MANIFEST),
        (
            "unknown-schema",
            r#"{"$schema":"https://example.invalid/plugin.json","name":"review"}"#,
        ),
        ("non-string-schema", r#"{"$schema":true,"name":"review"}"#),
        (
            "near-match-schema",
            r#"{"$schema":"https://antigravity.google/schemas/v2/plugin.json","name":"review"}"#,
        ),
    ] {
        tree.file(&format!("{root}/{BARE}"), manifest);
        tree.file(&format!("{root}/{FLAT_AGENT}"), PROMPT);
        tree.file(&format!("{root}/hooks.json"), "{}");
    }
    for vendor in [".claude-plugin", ".foreign-plugin"] {
        tree.file(&format!("{vendor}/{BARE}"), SCHEMA_MANIFEST);
        tree.file(&format!("{vendor}/{NESTED_AGENT}"), PROMPT);
        tree.file(&format!("{vendor}/hooks.json"), "{}");
    }
    tree.file(NESTED_AGENT, PROMPT);
    tree.file("hooks.json", "{}");

    let report = scan(&tree, &[]);
    assert_eq!(
        report["files_checked"],
        json!([{"path": ".claude-plugin/plugin.json", "kind": "plugin-manifest"}]),
        "{report}"
    );
}

#[test]
fn native_antigravity_vendor_manifest_is_active_when_both_exist() {
    let tree = repo();
    tree.file(BARE, SCHEMA_MANIFEST);
    tree.file(VENDOR, PATH_MANIFEST);
    tree.file(FLAT_AGENT, PROMPT);

    let report = scan(&tree, &[]);
    assert_eq!(
        report["files_checked"],
        json!([
            {"path": VENDOR, "kind": "plugin-manifest"},
            {"path": FLAT_AGENT, "kind": "antigravity-agent"}
        ]),
        "{report}"
    );
}

#[cfg(unix)]
#[test]
fn native_antigravity_hook_checks_use_plugin_paths_and_filesystem_modes() {
    use std::os::unix::fs::PermissionsExt;

    let tree = repo();
    tree.file(&format!("plugins/review/{VENDOR}"), PATH_MANIFEST);
    tree.file(ROOT_HOOK, HOOKS);
    for (path, executable) in HOOK_SCRIPTS
        .into_iter()
        .chain([("scripts/missing.sh", true)])
    {
        tree.file(path, "#!/bin/sh\nexit 0\n");
        let permissions = std::fs::Permissions::from_mode(if executable { 0o755 } else { 0o644 });
        std::fs::set_permissions(tree.path().join(path), permissions).unwrap();
    }

    for (args, expected_computed) in [(&[][..], 0), (&["--profile", "authoring"][..], 1)] {
        let report = scan(&tree, args);
        let hook_findings: Vec<_> = report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["path"] == ROOT_HOOK)
            .collect();
        assert!(
            hook_findings
                .iter()
                .all(|item| item["host"] == "antigravity"),
            "{report}"
        );
        let scripts: Vec<_> = hook_findings
            .iter()
            .filter(|item| item["rule"] == "WLH002")
            .map(|item| item["message"].as_str().unwrap())
            .collect();
        assert_eq!(scripts.len(), 2, "{report}");
        for (script, reason) in [
            (NONEXEC, "has no Unix execute bit"),
            (MISSING, "is missing"),
        ] {
            assert_eq!(
                scripts
                    .iter()
                    .filter(|message| message.contains(script) && message.contains(reason))
                    .count(),
                1,
                "{report}"
            );
        }
        let computed: Vec<_> = hook_findings
            .iter()
            .filter(|item| item["rule"] == "WLH003")
            .map(|item| item["message"].as_str().unwrap())
            .collect();
        assert_eq!(computed.len(), expected_computed, "{report}");
        assert!(
            computed.iter().all(|message| message.contains("computes")),
            "{report}"
        );
    }
}

fn embedded_hook_findings(manifest: (&str, &str), profiles: &[&'static str]) -> Vec<Finding> {
    let files = [
        manifest,
        (ROOT_HOOK, HOOKS),
        ("plugins/review/hooks/hooks.json", HOOKS),
        ("plugins/unrelated/hooks.json", HOOKS),
        ("plugins/review/skills/example/plugin.json", PATH_MANIFEST),
        (
            "plugins/review/skills/example/.antigravity-plugin/plugin.json",
            PATH_MANIFEST,
        ),
        ("plugins/review/skills/example/hooks.json", HOOKS),
        (
            EMBEDDED_SKILL,
            "---\nname: example\n---\nReview the files.\n",
        ),
        ("plugins/unrelated/example/plugin.json", PATH_MANIFEST),
        ("plugins/unrelated/example/hooks.json", HOOKS),
    ]
    .into_iter()
    .map(|(path, contents)| CompiledFile {
        path: path.into(),
        contents: Some(contents.into()),
    })
    .collect();
    let assets = HOOK_SCRIPTS
        .into_iter()
        .map(|(path, executable)| {
            let evidence = AssetEvidence {
                contents: None,
                executable: Some(executable),
            };
            (path.into(), evidence)
        })
        .collect();

    lint_compiled(CompilerInput {
        host: "antigravity",
        profiles,
        files,
        assets,
        marketplace: None,
        plugins: Default::default(),
    })
}

#[test]
fn embedded_antigravity_package_hooks_use_planned_script_modes() {
    let manifests = [
        ("plugins/review/plugin.json", PATH_MANIFEST),
        (
            "plugins/review/plugin.json",
            r#"{"$schema":"https://example.invalid/plugin.json","name":"review"}"#,
        ),
        (
            "plugins/review/.antigravity-plugin/plugin.json",
            PATH_MANIFEST,
        ),
    ];
    for (profiles, expected_computed) in [(&[][..], 0), (&["authoring"][..], 1)] {
        for manifest in manifests {
            let findings = embedded_hook_findings(manifest, profiles);
            let details: Vec<_> = findings
                .iter()
                .map(|item| (&item.path, item.host, &item.message))
                .collect();
            let scripts: Vec<_> = findings
                .iter()
                .filter(|item| item.rule() == &WLH002)
                .collect();
            let computed: Vec<_> = findings
                .iter()
                .filter(|item| item.rule() == &WLH003)
                .collect();
            assert_embedded_skill_checked(&findings);

            assert_eq!(scripts.len(), 2, "{manifest:?}, {profiles:?}: {details:?}");
            assert_eq!(
                computed.len(),
                expected_computed,
                "{manifest:?}, {profiles:?}: {details:?}"
            );
            for item in scripts.iter().chain(&computed) {
                assert_eq!(
                    (item.path.as_str(), item.host),
                    (ROOT_HOOK, Some("antigravity")),
                    "{details:?}"
                );
            }
            assert!(
                scripts
                    .iter()
                    .any(|item| item.related_path.as_deref() == Some(NONEXEC)),
                "{details:?}"
            );
            assert!(
                scripts.iter().any(|item| item.message.contains(MISSING)),
                "{details:?}"
            );
            assert!(
                computed
                    .iter()
                    .all(|item| item.message.contains("computes")),
                "{details:?}"
            );
        }
    }
}

fn assert_embedded_skill_checked(findings: &[Finding]) {
    let skill_checks: Vec<_> = findings
        .iter()
        .filter(|item| item.rule() == &WLS011 && item.message.contains("`description`"))
        .map(|item| (item.path.as_str(), item.host))
        .collect();
    assert_eq!(skill_checks, [(EMBEDDED_SKILL, Some("antigravity"))]);
}
