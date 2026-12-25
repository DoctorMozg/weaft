use super::*;

const CURSOR_INDEX: &str = "cursor/.cursor-plugin/marketplace.json";

fn assert_directory_package_metadata(project: &Collection, build: &str) {
    let claude = project.json("claude-code/plugins/alpha/.claude-plugin/plugin.json");
    assert_eq!(claude["icon"], "./.claude-plugin/icon.svg");
    assert_eq!(claude["dependencies"], json!(["helper"]));
    assert_eq!(
        project.bytes("claude-code/plugins/alpha/.claude-plugin/icon.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg"/>"#
    );
    for host in ["codex", "cursor", "opencode"] {
        let lines: Vec<_> = build
            .lines()
            .filter(|line| {
                line.contains(PLACEMENT_LINE)
                    && line.contains(host)
                    && line.contains("alpha")
                    && line.contains("icon.SVG")
            })
            .collect();
        assert_eq!(lines.len(), 1, "{host}: {build}");
        assert_eq!(lines[0].contains("README.md"), host != "codex", "{lines:?}");
        let members = inventory(&project.out(host));
        assert!(
            !members.keys().any(|path| path.contains("dependencies.json")
                || path.contains("icon-only")
                || path.contains("excluded")
                || path.to_ascii_lowercase().contains("icon.")),
            "{host}: {members:?}"
        );
    }
    let inline = String::from_utf8(project.bytes("opencode/plugins/alpha/index.ts")).unwrap();
    assert!(
        inline.contains("Review files.") && !inline.contains("dependencies"),
        "{inline}"
    );
    assert!(
        project
            .json("cursor/plugins/alpha/.cursor-plugin/plugin.json")
            .get("dependencies")
            .is_none()
    );
    assert!(project.json(CURSOR_INDEX).get("metadata").is_none());
}

fn assert_metadata_warning_order(command: &str, hosts: &str) {
    let project = Collection::new(hosts, MARKET_META);
    let docs = "documentation_url: https://example.com/docs\n";
    project.plugin(
        "zulu",
        &format!("{docs}support_url: https://example.com/help\n"),
        true,
    );
    project.plugin("alpha", docs, true);
    let diagnostics = approved(&project.run(command, &[]));
    let warnings: Vec<_> = diagnostics
        .lines()
        .filter(|line| line.contains(DROP_LINE))
        .collect();
    let mut expected = Vec::new();
    for host in ["codex", "cursor", "opencode"] {
        expected.push(format!(
            "warning{DROP_LINE}: `{host}` skips manifest metadata `documentation_url` for plugins `alpha`, `zulu`"
        ));
        if host != "opencode" {
            for field in INDEX_FIELDS {
                expected.push(format!(
                    "warning{DROP_LINE}: `{host}` skips manifest metadata `{field}` in the marketplace index"
                ));
            }
        }
        expected.push(format!(
            "warning{DROP_LINE}: `{host}` skips manifest metadata `support_url` for plugins `zulu`"
        ));
    }
    assert_eq!(warnings, expected, "{command} {hosts}: {diagnostics}");
    if command == "build" {
        for host in ["claude-code", "codex", "cursor", "opencode"] {
            assert!(project.out(host).is_dir(), "{host}: {diagnostics}");
        }
    }
}

#[test]
fn valid_https_authorities_preserve_authored_metadata() {
    let project = Collection::new("claude-code, codex", "");
    project.plugin(
        "review",
        "\
documentation_url: 'https://Docs.Example.com:8443/handbook?rev=1#intro'
support_url: 'https://192.168.1.255:8443/help'
privacy_policy_url: 'https://[2001:db8::1]:8443/privacy'
terms_of_service_url: 'https://terms.example.com?lang=en'
targets:
  codex:
    interface:
      website_url: 'https://[::1]/toolkit#intro'
",
        true,
    );
    approved(&project.run("build", &[]));
    approved(&project.run("lint", &[]));
    let claude = project.json(CLAUDE_MANIFEST);
    for (key, value) in [
        (
            "documentationUrl",
            "https://Docs.Example.com:8443/handbook?rev=1#intro",
        ),
        ("supportUrl", "https://192.168.1.255:8443/help"),
        ("privacyPolicyUrl", "https://[2001:db8::1]:8443/privacy"),
        ("termsOfServiceUrl", "https://terms.example.com?lang=en"),
    ] {
        assert_eq!(claude[key], value);
    }
    let codex = project.json(CODEX_MANIFEST);
    assert_eq!(
        codex["interface"]["privacyPolicyURL"],
        claude["privacyPolicyUrl"]
    );
    assert_eq!(
        codex["interface"]["termsOfServiceURL"],
        claude["termsOfServiceUrl"]
    );
    assert_eq!(
        codex["interface"]["websiteURL"],
        "https://[::1]/toolkit#intro"
    );

    project.plugin(
        "review",
        &interface_yaml("website_url: 'https://192.168.1.255:8443/toolkit'"),
        true,
    );
    approved(&project.run("build", &[]));
    approved(&project.run("lint", &[]));
    assert_eq!(
        project.json(CODEX_MANIFEST)["interface"]["websiteURL"],
        "https://192.168.1.255:8443/toolkit"
    );
}

#[test]
fn outer_and_nested_metadata_schemas_stay_closed_and_typed() {
    for (field, metadata, expected) in [
        ("icon", "icon: image.png\n".to_owned(), "unknown field"),
        ("logo", interface_yaml("logo: image.png"), "unknown field"),
        (
            "composerIcon",
            interface_yaml("composerIcon: image.png"),
            "unknown field",
        ),
        (
            "logo_dark",
            interface_yaml("logo_dark: image.png"),
            "unknown field",
        ),
        (
            "screenshots",
            interface_yaml("screenshots: [image.png]"),
            "unknown field",
        ),
        (
            "suggested_prompts",
            interface_yaml("suggested_prompts: [Review]"),
            "unknown field",
        ),
        (
            "nonesuch",
            "targets: {nonesuch: {}}\n".to_owned(),
            "unknown field",
        ),
        (
            "capabilities",
            interface_yaml("capabilities: Read"),
            "sequence",
        ),
        (
            "default_prompt",
            interface_yaml("default_prompt: Review"),
            "sequence",
        ),
    ] {
        let project = Collection::new("codex", "");
        project.plugin("review", &metadata, true);
        let outcome = project.run("build", &[]);
        let diagnostic = log(&outcome);
        assert!(!outcome.status.success(), "{field}: {diagnostic}");
        assert!(
            diagnostic.contains(expected) && diagnostic.contains(field),
            "{field}: {diagnostic}"
        );
    }
}

#[test]
fn invalid_codex_prompts_report_count_or_one_based_position() {
    let over = format!(" {}\t\u{2003}😀 ", "😀".repeat(511));
    for (prompts, count, position) in [
        (vec!["One", "Two", "Three", "Four"], true, None),
        (vec!["One", " \n\t\u{2003} "], false, Some("2")),
        (vec!["One", over.as_str()], false, Some("2")),
    ] {
        let project = Collection::new("codex", "");
        project.plugin("review", &prompt_yaml(&prompts), true);
        let diagnostic = assert_invalid_value(&project, "codex", &["review", "default_prompt"]);
        if count {
            assert!(diagnostic.contains('3'), "{diagnostic}");
        }
        if let Some(position) = position {
            let line = diagnostic
                .lines()
                .find(|line| line.contains("[WLP006 "))
                .unwrap();
            assert!(
                [
                    format!("[{position}]"),
                    format!("entry {position}"),
                    format!("position {position}"),
                    format!("prompt {position}"),
                    format!("#{position}")
                ]
                .iter()
                .any(|label| line.contains(label)),
                "{diagnostic}"
            );
        }
    }
}

#[test]
fn metadata_drop_diagnostics_are_grouped_across_directory_zip_preview_and_lint() {
    let project = drop_fixture();
    let build = approved(&project.run("build", &[]));
    assert_drops(
        &build,
        &["codex", "cursor", "opencode"],
        true,
        &["alpha", "zulu"],
    );
    assert_directory_package_metadata(&project, &build);

    for (command, args, hosts) in [
        ("build", &["--zip", "--target", "codex"][..], &["codex"][..]),
        ("preview", &["--target", "codex"][..], &["codex"][..]),
        (
            "lint",
            &["--strict"][..],
            &["codex", "cursor", "opencode"][..],
        ),
    ] {
        let result = approved(&project.run(command, args));
        assert_drops(&result, hosts, true, &["alpha", "zulu"]);
        if command == "preview" {
            assert!(
                result.contains("plugins/alpha/.codex-plugin/plugin.json"),
                "{result}"
            );
        }
    }
    let zip = read_stored_zip(&project.out("codex.zip"));
    let extracted = Scratch::new();
    materialize(&extracted, &zip);
    assert_eq!(inventory(&extracted), inventory(&project.out("codex")));
    let manifest = serde_json::from_slice::<Value>(
        zip["plugins/alpha/.codex-plugin/plugin.json"]
            .as_ref()
            .unwrap(),
    )
    .unwrap();
    assert!(manifest.get("dependencies").is_none());
    assert_eq!(
        manifest["interface"],
        json!({
            "displayName": "Review Toolkit",
            "privacyPolicyURL": "https://example.com/privacy",
            "termsOfServiceURL": "https://example.com/terms",
        })
    );
}

#[test]
fn build_orders_metadata_warnings_by_host_and_field() {
    assert_metadata_warning_order("build", "opencode, cursor, claude-code, codex");
}

#[test]
fn lint_orders_metadata_warnings_by_host_and_field() {
    assert_metadata_warning_order("lint", "opencode, cursor, claude-code, codex");
}

#[test]
fn build_groups_metadata_warnings_from_repeated_hosts() {
    assert_metadata_warning_order("build", "claude-code, codex, cursor, opencode, cursor");
}

#[test]
fn lint_groups_metadata_warnings_from_repeated_hosts() {
    assert_metadata_warning_order("lint", "claude-code, codex, cursor, opencode, cursor");
}

#[test]
fn sorted_unique_hosts_keep_the_same_metadata_warnings() {
    for command in ["build", "lint"] {
        assert_metadata_warning_order(command, "claude-code, codex, cursor, opencode");
    }
}
