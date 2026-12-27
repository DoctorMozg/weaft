use super::Fixture;
use predicates::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

const META: &str = "description: Inert fixture.\nversion: 1.0.0\nauthor: {name: Fixture}\n";
const OPTIONS_AND_MCP: &str = r#"
targets:
  codex: {mcp_servers: true}
user_config:
  enabled:
    type: boolean
    title: Enable the check
    description: Controls the check.
    default: false
  token:
    type: string
    title: API token
    description: Supplied at runtime.
    sensitive: true
  threshold:
    type: number
    title: Threshold
    description: Threshold for the check.
    default: 0.5
    min: 0
    max: 1
mcp_servers:
  offline:
    type: stdio
    command: /nonexistent/inert
    args: ["--fixture"]
    env: {FIXTURE_MODE: offline}
  remote:
    type: http
    url: http://127.0.0.1:9/mcp
"#;
const CODEX_POINTER: &str = "./.codex-plugin/mcp.json";

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn runtime_options_and_mcp_follow_the_selected_package_host() {
    let fx = Fixture::new("runtime-opts", &["claude-code", "codex"])
        .manifest_extra("mcp_servers: {shared: {command: /nonexistent/shared}}\n")
        .skill("opted", "check", "Use the plugin configuration.")
        .plugin_yaml("opted", &format!("{META}{OPTIONS_AND_MCP}"));

    fx.cmd("build")
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "`codex` skips manifest metadata `user_config`",
        ));
    let claude = fx.out().join("claude-code/plugins/opted");
    let claude_manifest = read_json(&claude.join(".claude-plugin/plugin.json"));
    assert_eq!(
        claude_manifest["userConfig"],
        json!({
            "enabled": {"type":"boolean","title":"Enable the check","description":"Controls the check.","default":false},
            "token": {"type":"string","title":"API token","description":"Supplied at runtime.","sensitive":true},
            "threshold": {"type":"number","title":"Threshold","description":"Threshold for the check.","default":0.5,"min":0,"max":1}
        })
    );
    let claude_mcp = read_json(&claude.join(".mcp.json"));
    assert_eq!(claude_mcp["mcpServers"]["offline"]["type"], "stdio");
    assert_eq!(claude_mcp["mcpServers"]["remote"]["type"], "http");
    assert!(claude_mcp["mcpServers"].get("shared").is_none());
    let market = read_json(&fx.out().join("claude-code/.claude-plugin/marketplace.json"));
    assert!(
        market["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry.get("userConfig").is_none())
    );

    let codex = fx.out().join("codex/plugins");
    let opted = codex.join("opted");
    let manifest = read_json(&opted.join(".codex-plugin/plugin.json"));
    assert_eq!(manifest["mcpServers"], CODEX_POINTER);
    assert!(manifest.get("userConfig").is_none());
    assert_eq!(
        read_json(&opted.join(CODEX_POINTER)),
        json!({"mcpServers": {
            "offline": {"command":"/nonexistent/inert","args":["--fixture"],"env":{"FIXTURE_MODE":"offline"}},
            "remote": {"url":"http://127.0.0.1:9/mcp"}
        }})
    );
    let fx = fx.plugin_yaml("opted", META);
    fx.cmd("build").assert().success();
    let rebuilt = read_json(&opted.join(".codex-plugin/plugin.json"));
    assert!(rebuilt.get("mcpServers").is_none());
}

#[test]
fn runtime_options_preserve_legacy_and_inherited_mcp_behavior() {
    let fx = Fixture::new("runtime-legacy", &["claude-code", "codex"])
        .manifest_extra("mcp_servers: {shared: {command: /nonexistent/shared}}\n")
        .skill("legacy", "check", "Legacy local definitions.")
        .plugin_yaml(
            "legacy",
            &format!("{META}mcp_servers: {{local: {{command: /nonexistent/local}}}}\n"),
        )
        .skill("inherited", "check", "Inherited definitions.")
        .plugin_yaml(
            "inherited",
            &format!("{META}targets: {{codex: {{mcp_servers: true}}}}\n"),
        );

    fx.cmd("build").assert().success();
    assert_eq!(
        read_json(&fx.out().join("claude-code/plugins/inherited/.mcp.json"))["mcpServers"]["shared"]
            ["command"],
        "/nonexistent/shared"
    );
    let codex = fx.out().join("codex/plugins");
    for plugin in ["legacy", "inherited"] {
        let pkg = codex.join(plugin);
        assert!(!pkg.join(CODEX_POINTER).exists());
        assert!(
            read_json(&pkg.join(".codex-plugin/plugin.json"))
                .get("mcpServers")
                .is_none()
        );
    }
}

#[test]
fn unsupported_opted_in_mcp_is_diagnosed_without_logging_values() {
    let fx = Fixture::new("runtime-refs", &["claude-code", "codex"]).plugin_yaml(
        "fixture",
        &format!(
            "{META}{}",
            r#"
targets:
  codex: {mcp_servers: true}
user_config:
  token: {type: string, title: Token, description: Supplied at runtime., sensitive: true}
mcp_servers:
  local:
    command: /nonexistent/inert
    env:
      EXAMPLE_TOKEN: "${user_config.token}"
"#
        ),
    );
    fx.cmd("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "cannot emit `mcp_servers.local` in a Codex package",
        ))
        .stderr(predicate::str::contains(
            "`env` must map names to literal strings",
        ))
        .stderr(predicate::str::contains("${user_config.token}").not());
    let claude = fx.out().join("claude-code/plugins/fixture");
    let mcp = read_json(&claude.join(".mcp.json"));
    assert_eq!(
        mcp["mcpServers"]["local"]["env"]["EXAMPLE_TOKEN"],
        "${user_config.token}"
    );
    assert!(!fx.out().join("codex/plugins/fixture").exists());
}

#[test]
fn runtime_option_omissions_include_hosts_without_packages() {
    let fx = Fixture::new("runtime-omit", &["claude-code", "agents-md"]).plugin_yaml(
        "fixture",
        &format!(
            "{META}{}",
            "
user_config:
  enabled: {type: boolean, title: Enabled, description: Controls the check., default: true}
"
        ),
    );
    fx.cmd("lint")
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "`agents-md` skips manifest metadata `user_config`",
        ))
        .stderr(predicate::str::contains("no package is emitted"));
    assert!(!fx.out().join("claude-code/plugins/fixture").exists());
}

#[test]
fn runtime_option_default_must_match_its_declared_type() {
    let fx = Fixture::new("runtime-invalid", &["claude-code"]).plugin_yaml(
        "fixture",
        &format!(
            "{META}{}",
            r#"
user_config:
  enabled: {type: boolean, title: Enabled, description: Controls the check., default: "false"}
"#
        ),
    );
    fx.cmd("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "invalid `user_config.enabled`: `default` does not match",
        ));
}
