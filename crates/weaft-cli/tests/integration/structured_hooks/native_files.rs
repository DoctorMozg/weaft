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
