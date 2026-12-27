use super::*;

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><rect width="48" height="48"/></svg>"#;

#[test]
fn codex_listing_paths_name_files_in_directory_and_zip_packages() {
    let project = Collection::new("codex", "");
    project.plugin(
        "review",
        "targets:
  codex:
    interface:
      logo: ./references/logo.svg
      composer_icon: skills/review/composer.svg
",
        true,
    );
    project.write("plugins/review/references/logo.svg", ICON);
    project.write("plugins/review/assets/composer.svg", ICON);

    approved(&project.run("build", &[]));
    let interface = json!({
        "logo": "./references/logo.svg",
        "composerIcon": "./skills/review/composer.svg"
    });
    assert_eq!(project.json(CODEX_MANIFEST)["interface"], interface);
    approved(&project.run("build", &["--zip", "--target", "codex"]));
    let archive = read_stored_zip(&project.out("codex.zip"));
    let manifest = serde_json::from_slice::<Value>(
        archive["plugins/review/.codex-plugin/plugin.json"]
            .as_ref()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["interface"], interface);
    for field in ["logo", "composerIcon"] {
        let path = interface[field]
            .as_str()
            .unwrap()
            .strip_prefix("./")
            .unwrap();
        let member = format!("plugins/review/{path}");
        assert_eq!(project.bytes(&format!("codex/{member}")), ICON.as_bytes());
        assert_eq!(archive[&member].as_deref(), Some(ICON.as_bytes()));
    }
    approved(&project.run("tokens", &[]));
}

#[test]
fn codex_manifest_registers_native_hooks_mcp_and_streamed_listing_assets() {
    let project = Collection::new("codex", "");
    project.plugin(
        "review",
        "targets:
  codex:
    mcp_servers: true
    interface: {logo: branding/logo.svg}
mcp_servers:
  example: {command: /nonexistent/inert}
native_hooks:
  codex:
    - from: native/hooks.json
      path: hooks/hooks.json
package_files:
  - path: branding/logo.svg
    targets: [codex]
",
        false,
    );
    let hooks = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"true"}]}]}}"#;
    project.write("plugins/review/native/hooks.json", hooks);
    project.write("plugins/review/branding/logo.svg", ICON);

    approved(&project.run("build", &[]));
    let manifest = project.json(CODEX_MANIFEST);
    assert_eq!(manifest["hooks"], "./hooks/hooks.json");
    assert_eq!(manifest["mcpServers"], "./.codex-plugin/mcp.json");
    assert_eq!(manifest["interface"]["logo"], "./branding/logo.svg");

    approved(&project.run("build", &["--zip", "--target", "codex"]));
    let archive = read_stored_zip(&project.out("codex.zip"));
    for path in [
        ".codex-plugin/plugin.json",
        ".codex-plugin/mcp.json",
        "hooks/hooks.json",
        "branding/logo.svg",
    ] {
        let member = format!("plugins/review/{path}");
        assert_eq!(
            archive[&member].as_deref(),
            Some(project.bytes(&format!("codex/{member}")).as_slice()),
            "{path}"
        );
    }
}

#[test]
fn codex_listing_rejects_paths_outside_the_owned_package_inventory() {
    let project = Collection::new("codex, claude-code", "");
    project.write("plugins/review/unpublished/logo.svg", ICON);
    for (field, value) in [
        ("logo", "unpublished/logo.svg"),
        ("logo", "/references/logo.svg"),
        ("composer_icon", "references/../references/logo.svg"),
        ("composer_icon", "C:/logo.svg"),
        ("logo", "references\\logo.svg"),
        ("logo", "skills/review/SKILL.md"),
    ] {
        project.plugin(
            "review",
            &interface_yaml(&format!("{field}: {}", json!(value))),
            true,
        );
        let outcome = project.run("build", &[]);
        let diagnostics = log(&outcome);
        assert!(!outcome.status.success(), "{value}: {diagnostics}");
        assert!(
            diagnostics
                .lines()
                .any(|line| line.contains("error[WLP006 manifest-value]")
                    && line.contains("codex")
                    && line.contains("review")
                    && line.contains(field)),
            "{value}: {diagnostics}"
        );
        assert!(!project.out(CODEX_MANIFEST).exists());
        assert!(project.out(CLAUDE_MANIFEST).is_file());
    }
}
