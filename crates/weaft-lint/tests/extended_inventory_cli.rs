//! Host attribution and marketplace identity through the public JSON inventory.

#![allow(clippy::unwrap_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;

use common::Tree;
use serde_json::{Value, json};

fn repo() -> Tree {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "# Project instructions\n");
    tree
}

fn scan(tree: &Tree) -> Value {
    let result = tree.cmd().args(["--format", "json"]).assert().success();
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

fn checked_count(scan: &Value, path: &str) -> usize {
    scan["files_checked"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["path"] == path)
        .count()
}

fn findings<'a>(scan: &'a Value, rule: &str) -> Vec<&'a Value> {
    scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["rule"] == rule)
        .collect()
}

#[test]
fn shared_hooks_get_one_inventory_row_and_a_check_for_each_selected_host() {
    let tree = repo();
    let shared = "plugins/shared/hooks/hooks.json";
    let unrelated = "project/hooks/hooks.json";
    for host in ["claude", "cursor"] {
        tree.file(
            &format!("plugins/shared/.{host}-plugin/plugin.json"),
            r#"{"name":"shared"}"#,
        );
    }
    for path in [shared, unrelated] {
        tree.file(path, "{\"hooks\":");
    }

    for selected in [None, Some("claude-code"), Some("cursor")] {
        if let Some(host) = selected {
            tree.file(
                "weaft-lint.toml",
                format!("version = 1\nhosts = {}\n", json!([host])),
            );
        }
        let scan = scan(&tree);
        assert_eq!(checked_count(&scan, shared), 1, "{scan}");
        assert_eq!(checked_count(&scan, unrelated), 0, "{scan}");
        let mut found_hosts = Vec::new();
        for finding in findings(&scan, "WLH001") {
            assert_eq!(finding["path"], shared, "{scan}");
            assert_eq!(finding["severity"], "warning", "{scan}");
            found_hosts.push(finding["host"].as_str().unwrap());
        }
        found_hosts.sort_unstable();
        let expected: &[&str] = if selected.is_some() {
            selected.as_slice()
        } else {
            &["claude-code", "cursor"]
        };
        assert_eq!(found_hosts.as_slice(), expected, "{scan}");
    }
}

#[test]
fn codex_marketplace_hooks_are_inventoried_without_claude_or_cursor_checks() {
    let tree = repo();
    let market = ".agents/plugins/marketplace.json";
    let manifest = "plugins/codex-only/.codex-plugin/plugin.json";
    let hooks = "plugins/codex-only/hooks/hooks.json";
    tree.file(
        market,
        json!({
            "name": "codex-market",
            "plugins": [{
                "name": "codex-only",
                "source": {"source": "local", "path": "./plugins/codex-only"},
                "policy": {"installation": "AVAILABLE", "authentication": "ON_INSTALL"},
                "category": "Productivity"
            }]
        })
        .to_string(),
    );
    tree.file(manifest, r#"{"name":"codex-only"}"#);
    tree.file(hooks, "{\"hooks\":");

    let scan = scan(&tree);
    for path in [market, manifest, hooks] {
        assert_eq!(checked_count(&scan, path), 1, "{path}\n{scan}");
    }
    assert!(findings(&scan, "WLH001").is_empty(), "{scan}");
}

#[test]
fn antigravity_co_reads_flat_package_agents_with_each_hosts_own_checks() {
    let tree = repo();
    for (root, vendor, kind, other_host, other_field) in [
        (
            "plugins/with-claude",
            ".claude-plugin",
            "claude-subagent",
            "claude-code",
            "`background`",
        ),
        (
            "plugins/with-cursor",
            ".cursor-plugin",
            "cursor-agent",
            "cursor",
            "`readonly`",
        ),
    ] {
        let path = format!("{root}/agents/review.md");
        for manifest_dir in [vendor, ".antigravity-plugin"] {
            tree.file(
                &format!("{root}/{manifest_dir}/plugin.json"),
                r#"{"name":"review"}"#,
            );
        }
        tree.file(
            &format!("{root}/plugin.json"),
            include_str!("fixtures/antigravity_packages/manifest.json"),
        );
        tree.file(
            &path,
            include_str!("fixtures/antigravity_packages/shared-agent.md"),
        );

        let result = scan(&tree);
        let rows: Vec<_> = result["files_checked"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["path"] == path)
            .collect();
        assert_eq!(rows, [&json!({"path": path, "kind": kind})], "{result}");

        let fields: Vec<_> = findings(&result, "WLS011")
            .into_iter()
            .filter(|item| item["path"] == path)
            .collect();
        assert_eq!(fields.len(), 4, "{result}");
        for (host, field) in [
            ("antigravity", "`model`"),
            ("antigravity", "`subagent`"),
            (other_host, "`model`"),
            (other_host, other_field),
        ] {
            let count = fields
                .iter()
                .filter(|item| {
                    item["host"] == host && item["message"].as_str().unwrap().contains(field)
                })
                .count();
            assert_eq!(count, 1, "{host} {field}: {result}");
        }
    }
}

#[test]
fn package_agent_readers_keep_the_primary_memory_kind() {
    let tree = repo();
    let path = "agents/CLAUDE.md";
    for host in ["claude", "cursor", "antigravity"] {
        tree.file(
            &format!(".{host}-plugin/plugin.json"),
            r#"{"name":"review"}"#,
        );
    }
    tree.file(
        path,
        include_str!("fixtures/antigravity_packages/shared-agent.md"),
    );

    for inputs in [&[][..], &[path][..]] {
        let result = tree
            .cmd()
            .args(["--format", "json"])
            .args(inputs)
            .assert()
            .success();
        let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
        assert_eq!(checked_count(&report, path), 1, "{report}");
        assert!(
            report["files_checked"]
                .as_array()
                .unwrap()
                .contains(&json!({"path": path, "kind": "claude-memory"})),
            "{report}"
        );
        let mut model_hosts: Vec<_> = findings(&report, "WLS011")
            .into_iter()
            .filter(|item| {
                item["path"] == path && item["message"].as_str().unwrap().contains("`model`")
            })
            .map(|item| item["host"].as_str().unwrap())
            .collect();
        model_hosts.sort_unstable();
        assert_eq!(
            model_hosts,
            ["antigravity", "claude-code", "cursor"],
            "{report}"
        );
    }
}

#[test]
fn selecting_antigravity_admits_a_package_agent_with_pi_inventory_kind() {
    let tree = repo();
    let path = ".pi/agents/review.md";
    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = [\"antigravity\"]\n",
    );
    tree.file(
        ".pi/.antigravity-plugin/plugin.json",
        r#"{"name":"review"}"#,
    );
    tree.file(path, "---\nname: review\n---\nReview the files.\n");

    for (inputs, kind) in [(&[][..], "pi-agent"), (&[path][..], "prompt")] {
        let result = tree
            .cmd()
            .args(["--format", "json"])
            .args(inputs)
            .assert()
            .success();
        let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
        assert_eq!(checked_count(&report, path), 1, "{report}");
        assert!(
            report["files_checked"]
                .as_array()
                .unwrap()
                .contains(&json!({"path": path, "kind": kind})),
            "{report}"
        );
        let fields = findings(&report, "WLS011");
        assert_eq!(fields.len(), 1, "{report}");
        assert_eq!(fields[0]["path"], path, "{report}");
        assert_eq!(fields[0]["host"], "antigravity", "{report}");
    }
}

#[test]
fn cursor_checks_tools_on_primary_and_evidenced_alternate_package_agents() {
    let tree = repo();
    let primary = "agents/review.md";
    let alternate = ".pi/agents/review.md";
    let pi_only = "nested/.pi/agents/review.md";
    tree.git_dir("nested");
    tree.file("weaft-lint.toml", "version = 1\nhosts = ['cursor']\n");
    for root in ["", ".pi/"] {
        for host in ["antigravity", "cursor"] {
            tree.file(
                &format!("{root}.{host}-plugin/plugin.json"),
                r#"{"name":"review"}"#,
            );
        }
    }
    for path in [primary, alternate, pi_only] {
        tree.file(
            path,
            "---\nname: review\ndescription: Reviews files.\ntools: Read\n---\nReview the files.\n",
        );
    }

    for (inputs, expected) in [
        (
            &[][..],
            vec![(alternate, "pi-agent"), (primary, "cursor-agent")],
        ),
        (
            &[primary, alternate][..],
            vec![(alternate, "prompt"), (primary, "prompt")],
        ),
        (&[pi_only][..], vec![(pi_only, "prompt")]),
    ] {
        let result = tree
            .cmd()
            .args(["--format", "json"])
            .args(inputs)
            .assert()
            .success();
        let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
        let files = report["files_checked"].as_array().unwrap();
        for (path, kind) in expected {
            let row = json!({"path": path, "kind": kind});
            assert_eq!(checked_count(&report, path), 1, "{report}");
            assert!(files.contains(&row), "{report}");
        }

        let tools_paths: Vec<_> = findings(&report, "WLC008")
            .iter()
            .map(|item| {
                assert_eq!(item["host"], "cursor", "{report}");
                assert!(item["message"].as_str().unwrap().contains("`tools`"));
                item["path"].as_str().unwrap()
            })
            .collect();
        let expected_paths = if inputs == [pi_only] {
            &[][..]
        } else {
            &[alternate, primary][..]
        };
        assert_eq!(tools_paths, expected_paths, "{report}");
    }
}

#[test]
fn cursor_package_evidence_applies_without_an_antigravity_manifest() {
    let tree = repo();
    let agent = ".agents/agents/review.md";
    let unproven = "nested/.agents/agents/review.md";
    tree.git_dir("nested");
    tree.file(".agents/.cursor-plugin/plugin.json", r#"{"name":"review"}"#);
    for path in [agent, unproven] {
        tree.file(
            path,
            "---\nname: review\ndescription: Reviews files.\ntools: Read\n---\nReview the files.\n",
        );
    }

    for hosts in [
        None,
        Some("['cursor']"),
        Some("['cursor', 'antigravity', 'pi']"),
    ] {
        if let Some(hosts) = hosts {
            tree.file("weaft-lint.toml", format!("version = 1\nhosts = {hosts}\n"));
        }
        for (inputs, path, kind) in [
            (&[][..], agent, "antigravity-agent"),
            (&[".agents/agents"][..], agent, "antigravity-agent"),
            (&[agent][..], agent, "prompt"),
            (&[unproven][..], unproven, "prompt"),
        ] {
            let result = tree
                .cmd()
                .args(["--format", "json"])
                .args(inputs)
                .assert()
                .success();
            let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
            assert_eq!(checked_count(&report, path), 1, "{report}");
            assert!(
                report["files_checked"]
                    .as_array()
                    .unwrap()
                    .contains(&json!({"path": path, "kind": kind})),
                "{report}"
            );
            assert!(
                findings(&report, "WLS011")
                    .iter()
                    .all(|item| item["host"] != "cursor"),
                "{report}"
            );
            let warnings = findings(&report, "WLC008");
            if path == agent {
                assert_eq!(warnings.len(), 1, "{report}");
                assert_eq!(warnings[0]["path"], agent, "{report}");
                assert_eq!(warnings[0]["host"], "cursor", "{report}");
                assert!(warnings[0]["message"].as_str().unwrap().contains("`tools`"));
            } else {
                assert!(warnings.is_empty(), "{report}");
            }
        }
    }
}

const CURSOR_AGENT_PATHS: [&str; 3] = [
    "package/agents/review.md",
    ".agents/agents/review.md",
    "unproven/.agents/agents/review.md",
];

fn cursor_package_agents(fields: &str) -> Tree {
    let tree = repo();
    for root in ["package", ".agents"] {
        tree.file(
            &format!("{root}/.cursor-plugin/plugin.json"),
            r#"{"name":"review"}"#,
        );
    }
    for path in CURSOR_AGENT_PATHS {
        tree.file(
            path,
            format!("---\nname: review\n{fields}---\nReview the files.\n"),
        );
    }
    tree
}

fn assert_checked_kind(report: &Value, path: &str, kind: Option<&str>) {
    assert_eq!(
        checked_count(report, path),
        usize::from(kind.is_some()),
        "{report}"
    );
    if let Some(kind) = kind {
        assert!(
            report["files_checked"]
                .as_array()
                .unwrap()
                .contains(&json!({"path": path, "kind": kind})),
            "{report}"
        );
    }
}

#[test]
fn cursor_package_agent_fields_use_the_effective_kind() {
    let [ordinary, overlap, unproven] = CURSOR_AGENT_PATHS;
    let tree = cursor_package_agents(
        "description: Reviews files.\ntools: [Read]\nreadonly: invalid\nsubagent: invalid\n",
    );

    for (hosts, cursor, antigravity) in [
        ("['cursor']", true, false),
        ("['cursor', 'antigravity']", true, true),
        ("['antigravity']", false, true),
    ] {
        tree.file("weaft-lint.toml", format!("version = 1\nhosts = {hosts}\n"));
        let report = scan(&tree);
        assert_checked_kind(&report, ordinary, cursor.then_some("cursor-agent"));
        assert_checked_kind(&report, overlap, Some("antigravity-agent"));
        assert_checked_kind(
            &report,
            unproven,
            antigravity.then_some("antigravity-agent"),
        );

        let cursor_paths = if cursor {
            &[overlap, ordinary][..]
        } else {
            &[]
        };
        for (rule, field) in [("WLC008", "tools"), ("WLS011", "readonly")] {
            let paths: Vec<_> = findings(&report, rule)
                .into_iter()
                .filter(|item| item["host"] == "cursor")
                .map(|item| {
                    assert_eq!(item["severity"], "warning", "{report}");
                    assert!(
                        item["message"]
                            .as_str()
                            .unwrap()
                            .contains(&format!("`{field}`"))
                    );
                    item["path"].as_str().unwrap()
                })
                .collect();
            assert_eq!(paths, cursor_paths, "{rule}: {report}");
        }

        let antigravity_fields: Vec<_> = findings(&report, "WLS011")
            .into_iter()
            .filter(|item| item["host"] == "antigravity")
            .map(|item| {
                assert_eq!(item["severity"], "warning", "{report}");
                assert!(item["message"].as_str().unwrap().contains("`subagent`"));
                item["path"].as_str().unwrap()
            })
            .collect();
        let expected = if antigravity {
            &[overlap, unproven][..]
        } else {
            &[]
        };
        assert_eq!(antigravity_fields, expected, "{report}");
    }
}

#[test]
fn cursor_package_agent_yaml_uses_the_effective_kind() {
    let [ordinary, overlap, unproven] = CURSOR_AGENT_PATHS;
    let tree = cursor_package_agents("description: @invalid\n");

    for (hosts, overlap_host, checked) in [
        ("['cursor']", "cursor", false),
        ("['cursor', 'antigravity']", "antigravity", true),
        ("['antigravity']", "antigravity", true),
    ] {
        tree.file("weaft-lint.toml", format!("version = 1\nhosts = {hosts}\n"));
        let report = scan(&tree);
        assert_checked_kind(&report, overlap, Some("antigravity-agent"));
        assert_checked_kind(&report, unproven, checked.then_some("antigravity-agent"));

        let yaml = findings(&report, "WLS004");
        let attributions: Vec<_> = yaml
            .iter()
            .map(|item| {
                assert_eq!(item["severity"], "warning", "{report}");
                (
                    item["path"].as_str().unwrap(),
                    item["host"].as_str().unwrap(),
                )
            })
            .collect();
        let mut expected = vec![(overlap, overlap_host)];
        if hosts.contains("cursor") {
            expected.push((ordinary, "cursor"));
        }
        if checked {
            expected.push((unproven, "antigravity"));
        }
        expected.sort_unstable();
        assert_eq!(attributions, expected, "{report}");
        assert!(findings(&report, "WLC008").is_empty(), "{report}");
    }
}

#[test]
fn cursor_selected_reader_reports_overlapping_memory_yaml() {
    let tree = repo();
    let path = ".agents/agents/CLAUDE.md";
    tree.file(".agents/.cursor-plugin/plugin.json", r#"{"name":"review"}"#);
    tree.file(
        path,
        "---\nname: review\ndescription: @invalid\n---\nReview the files.\n",
    );
    tree.file("weaft-lint.toml", "version = 1\nhosts = ['cursor']\n");

    let report = scan(&tree);
    assert_checked_kind(&report, path, Some("claude-memory"));
    assert_single_yaml_warning(&report, path, "cursor");
}

#[test]
fn cursor_selected_reader_reports_dual_manifest_agent_yaml() {
    let tree = repo();
    let path = ".agents/agents/review.md";
    for vendor in ["antigravity", "cursor"] {
        tree.file(
            &format!(".agents/.{vendor}-plugin/plugin.json"),
            r#"{"name":"review"}"#,
        );
    }
    tree.file(
        path,
        "---\nname: review\ndescription: @invalid\n---\nReview the files.\n",
    );

    for (hosts, expected_host) in [
        ("['cursor']", "cursor"),
        ("['cursor', 'antigravity']", "antigravity"),
        ("['antigravity']", "antigravity"),
    ] {
        tree.file("weaft-lint.toml", format!("version = 1\nhosts = {hosts}\n"));
        let report = scan(&tree);
        assert_checked_kind(&report, path, Some("antigravity-agent"));
        assert_single_yaml_warning(&report, path, expected_host);
    }
}

fn assert_single_yaml_warning(report: &Value, path: &str, host: &str) {
    let yaml = findings(report, "WLS004");
    assert_eq!(yaml.len(), 1, "{report}");
    assert_eq!(yaml[0]["path"], path, "{report}");
    assert_eq!(yaml[0]["host"], host, "{report}");
    assert_eq!(yaml[0]["severity"], "warning", "{report}");
}

#[test]
fn cursor_package_agent_yaml_stays_a_prompt_when_named_directly() {
    let [_, overlap, _] = CURSOR_AGENT_PATHS;
    let tree = cursor_package_agents("description: @invalid\n");
    tree.file("weaft-lint.toml", "version = 1\nhosts = ['cursor']\n");
    let result = tree
        .cmd()
        .args(["--format", "json", overlap])
        .assert()
        .success();
    let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
    assert_checked_kind(&report, overlap, Some("prompt"));
    assert!(findings(&report, "WLS004").is_empty(), "{report}");
    let prompts = findings(&report, "WLM001");
    assert_eq!(prompts.len(), 1, "{report}");
    assert_eq!(prompts[0]["path"], overlap, "{report}");
    assert_eq!(prompts[0]["severity"], "warning", "{report}");
    assert!(prompts[0]["host"].is_null(), "{report}");
}

#[cfg(unix)]
#[test]
fn marketplace_index_alias_must_stay_in_its_checkout() {
    let hooks = "plugins/review/hooks/hooks.json";
    let metadata = json!({
        "name": "fixture",
        "owner": {"name": "Fixture"},
        "plugins": [
            {"name": "review", "source": "./plugins/review", "dependencies": ["missing"]},
            {"name": "missing", "source": "./plugins/missing"}
        ]
    })
    .to_string();

    for vendor in ["cursor", "claude"] {
        let index = format!(".{vendor}-plugin/marketplace.json");
        for (directory, accepted) in [("nested", false), ("local", true)] {
            let tree = repo();
            tree.git_dir("nested");
            let target = format!("{directory}/catalog.json");
            tree.file(&target, &metadata);
            tree.file(hooks, "{\"hooks\":");
            tree.symlink(&index, target);

            let report = scan(&tree);
            let skipped = report["skipped"].as_array().unwrap();
            assert_eq!(
                checked_count(&report, &index),
                usize::from(accepted),
                "{report}"
            );
            assert_eq!(
                checked_count(&report, hooks),
                usize::from(accepted),
                "{report}"
            );
            assert_eq!(
                findings(&report, "WLH001").len(),
                usize::from(accepted),
                "{report}"
            );
            assert_eq!(
                findings(&report, "WLP016").len(),
                usize::from(accepted && vendor == "claude"),
                "{report}"
            );
            if accepted {
                assert!(skipped.is_empty(), "{report}");
                assert!(
                    report["files_checked"]
                        .as_array()
                        .unwrap()
                        .contains(&json!({"path": index, "kind": "marketplace-manifest"})),
                    "{report}"
                );
            } else {
                assert_eq!(skipped.len(), 1, "{report}");
                assert_eq!(skipped[0]["path"], index, "{report}");
                assert!(
                    !skipped[0]["reason"].as_str().unwrap().is_empty(),
                    "{report}"
                );
            }
        }
    }
}

#[test]
fn antigravity_and_claude_co_read_one_package_skill() {
    let tree = repo();
    let skill = "plugins/shared/skills/review/SKILL.md";
    tree.file(
        "plugins/shared/.claude-plugin/plugin.json",
        r#"{"name":"shared"}"#,
    );
    tree.file(
        "plugins/shared/.antigravity-plugin/plugin.json",
        r#"{"name":"shared"}"#,
    );
    tree.file(
        skill,
        "---\nname: false\ndescription: Reviews files.\n---\nReview the files.\n",
    );

    let result = scan(&tree);
    let rows: Vec<_> = result["files_checked"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["path"] == skill)
        .collect();
    assert_eq!(
        rows,
        [&json!({"path": skill, "kind": "claude-skill"})],
        "{result}"
    );

    let mut hosts: Vec<_> = findings(&result, "WLS011")
        .into_iter()
        .filter(|item| item["path"] == skill)
        .map(|item| {
            assert!(
                item["message"].as_str().unwrap().contains("`name`"),
                "{result}"
            );
            item["host"].as_str().unwrap()
        })
        .collect();
    hosts.sort_unstable();
    assert_eq!(hosts, ["antigravity", "claude-code"], "{result}");
}

#[test]
fn entry_only_plugins_resolve_same_name_dependencies_in_their_own_marketplace() {
    let tree = repo();
    let available = "available/.claude-plugin/marketplace.json";
    let unavailable = "unavailable/.claude-plugin/marketplace.json";
    let consumer = "available/plugins/consumer/agents/dispatch.md";
    let audit = "available/plugins/audit/agents/check.md";
    let write_market = |path: &str, name: &str, declare_audit: bool| {
        let mut entry = json!({"name": "consumer", "source": "./plugins/consumer"});
        if declare_audit {
            entry["dependencies"] = json!(["audit"]);
        }
        tree.file(
            path,
            json!({
                "name": name,
                "owner": {"name": "Fixture"},
                "plugins": [entry, {"name": "audit", "source": "./plugins/audit"}]
            })
            .to_string(),
        );
    };
    write_market(available, "available", true);
    write_market(unavailable, "unavailable", true);
    tree.dir("unavailable/plugins/consumer");
    tree.file(
        consumer,
        "---\nname: dispatch\ndescription: Delegates a file review.\ntools: ['Agent(audit:check)']\n---\nDelegate the review.\n",
    );
    tree.file(
        audit,
        "---\nname: check\ndescription: Reviews files.\n---\nReview the files.\n",
    );

    let declared = scan(&tree);
    for path in [available, unavailable, consumer, audit] {
        assert_eq!(checked_count(&declared, path), 1, "{path}\n{declared}");
    }
    let missing = findings(&declared, "WLP016");
    assert_eq!(missing.len(), 1, "{declared}");
    assert_eq!(missing[0]["path"], unavailable, "{declared}");
    assert_eq!(missing[0]["host"], "claude-code", "{declared}");
    assert!(missing[0]["message"].as_str().unwrap().contains("audit"));

    write_market(available, "available", false);
    let undeclared = scan(&tree);
    assert!(
        findings(&undeclared, "WLP016")
            .iter()
            .any(|finding| finding["path"] == consumer
                && finding["message"].as_str().unwrap().contains("audit")),
        "{undeclared}"
    );
}
