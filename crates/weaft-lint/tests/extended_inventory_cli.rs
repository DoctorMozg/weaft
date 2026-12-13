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
