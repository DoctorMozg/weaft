use super::*;

const NATIVE: &str = r#"{"description":"A native fixture","hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"true","shell":"bash"}]}]}}"#;

#[test]
fn native_files_replace_only_the_selected_host_and_keep_registration_order() {
    let fx = Collection::new(BOTH, "");
    fx.plugin("memo", MEMO, &["memory-inject.sh"]);
    fx.write("plugins/memo/plugin.yaml", format!("{PLUGIN_INFO}native_hooks:\n  claude-code:\n    - from: native/default.json\n      path: hooks/hooks.json\n    - from: native/first.json\n      path: config/first.json\n    - from: native/last.json\n      path: hooks/last.json\n"));
    for source in ["default", "first", "last"] {
        fx.write(&format!("plugins/memo/native/{source}.json"), NATIVE);
    }
    succeeded(&fx.run(&["build", "--out", "out"]), "native and fallback");
    let manifest: Value =
        serde_json::from_slice(&fx.read(&manifest_path("claude-code", "memo"))).unwrap();
    assert_eq!(
        manifest["hooks"],
        serde_json::json!(["./config/first.json", "./hooks/last.json"])
    );
    assert_eq!(
        fx.read("out/claude-code/plugins/memo/hooks/hooks.json"),
        NATIVE.as_bytes()
    );
    assert_eq!(
        fx.read("out/claude-code/plugins/memo/config/first.json"),
        NATIVE.as_bytes()
    );
    assert!(text(&fx.read("out/codex/plugins/memo/hooks/hooks.json")).contains("memory-inject.sh"));
    succeeded(
        &fx.run(&["build", "--zip", "--target", "claude-code", "--out", "zip"]),
        "native ZIP",
    );
    let written = read_stored_zip(&fx.root().join("zip/claude-code.zip"));
    assert_eq!(
        written["plugins/memo/config/first.json"].as_deref(),
        Some(NATIVE.as_bytes())
    );
    assert!(!written.keys().any(|path| path.contains("/native/")));
}

#[test]
fn verified_codex_native_file_can_anchor_a_package() {
    let fx = Collection::new("codex", "");
    fx.write("plugins/memo/plugin.yaml", format!("{PLUGIN_INFO}native_hooks:\n  codex:\n    - from: native/codex.json\n      path: hooks/hooks.json\n"));
    fx.write(
        "plugins/memo/native/codex.json",
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"true"}]}]}}"#,
    );
    succeeded(&fx.run(&["build", "--out", "out"]), "native only");
    let manifest: Value =
        serde_json::from_slice(&fx.read(&manifest_path("codex", "memo"))).unwrap();
    assert_eq!(manifest["hooks"], "./hooks/hooks.json");
}

#[test]
fn rejected_native_destination_withholds_only_its_host() {
    let fx = Collection::new(BOTH, "");
    fx.plugin("memo", MEMO, &["memory-inject.sh"]);
    fx.write("plugins/memo/plugin.yaml", format!("{PLUGIN_INFO}native_hooks:\n  claude-code:\n    - from: native/high.json\n      path: .MCP.json\n"));
    fx.write("plugins/memo/native/high.json", NATIVE);
    let result = fx.run(&["build", "--out", "out"]);
    assert_eq!(result.status.code(), Some(1), "{}", log(&result));
    assert!(stderr(&result).contains("reserved"), "{}", log(&result));
    assert!(!fx.exists("out/claude-code/plugins/memo"));
    assert!(fx.exists("out/codex/plugins/memo/hooks/hooks.json"));
}

const CLAUDE_MODULE: &str = r#"{"hooks":{},"modules":["./lib/register.ts"]}"#;

#[test]
fn claude_modules_preserve_their_registration_and_types_in_both_outputs() {
    let fx = Collection::new(BOTH, "");
    fx.plugin("memo", MEMO, &["memory-inject.sh"]);
    fx.write(
        "plugins/memo/plugin.yaml",
        format!(
            "{PLUGIN_INFO}native_hooks:
  claude-code:
    - from: native/modules.json
      path: config/modules.json
targets:
  claude-code:
    types: config/lib/types.d.ts
package_files:
  - path: config/lib/register.ts
    targets: [claude-code]
  - path: config/lib/types.d.ts
    targets: [claude-code]
"
        ),
    );
    fx.write("plugins/memo/native/modules.json", CLAUDE_MODULE);
    fx.write(
        "plugins/memo/config/lib/register.ts",
        "export function register() {}\n",
    );
    fx.write(
        "plugins/memo/config/lib/types.d.ts",
        "export type Note = string\n",
    );
    succeeded(&fx.run(&["build", "--out", "out"]), "Claude module build");
    succeeded(
        &fx.run(&["build", "--zip", "--target", "claude-code", "--out", "zip"]),
        "Claude module ZIP",
    );
    let manifest: Value =
        serde_json::from_slice(&fx.read(&manifest_path("claude-code", "memo"))).unwrap();
    assert_eq!(
        manifest["hooks"],
        serde_json::json!(["./config/modules.json"])
    );
    assert_eq!(manifest["types"], "./config/lib/types.d.ts");
    let codex: Value = serde_json::from_slice(&fx.read(&manifest_path("codex", "memo"))).unwrap();
    assert!(codex.get("types").is_none());
    assert!(!fx.exists("out/codex/plugins/memo/config"));
    let zip = read_stored_zip(&fx.root().join("zip/claude-code.zip"));
    for name in ["modules.json", "lib/register.ts", "lib/types.d.ts"] {
        let path = format!("plugins/memo/config/{name}");
        let directory = fx.read(&format!("out/claude-code/{path}"));
        assert_eq!(zip[&path].as_deref(), Some(directory.as_slice()));
    }
    assert_eq!(
        fx.read("out/claude-code/plugins/memo/config/modules.json"),
        CLAUDE_MODULE.as_bytes()
    );
}

#[test]
fn module_registration_requires_a_contained_declared_file_and_claude_target() {
    for (host, destination, module, diagnostic) in [
        (
            "claude-code",
            "config/modules.json",
            "./lib/register.ts",
            "Claude package_files entry",
        ),
        (
            "claude-code",
            "config/modules.json",
            "./../register.ts",
            "portable relative file path",
        ),
        (
            "codex",
            "hooks/hooks.json",
            "./lib/register.ts",
            "unsupported hook document field `modules`",
        ),
    ] {
        let fx = Collection::new(host, "");
        fx.write(
            "plugins/memo/plugin.yaml",
            format!("{PLUGIN_INFO}native_hooks:\n  {host}:\n    - from: native/modules.json\n      path: {destination}\n"),
        );
        fx.write(
            "plugins/memo/native/modules.json",
            format!(r#"{{"hooks":{{}},"modules":["{module}"]}}"#),
        );
        let result = fx.run(&["build", "--out", "out"]);
        assert_eq!(result.status.code(), Some(1), "{}", log(&result));
        assert!(stderr(&result).contains(diagnostic), "{}", log(&result));
        assert!(!fx.exists(&format!("out/{host}/plugins/memo")));
    }
}
