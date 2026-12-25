use super::*;

const CLAUDE_INDEX: &str = "claude-code/.claude-plugin/marketplace.json";

fn assert_native_indexes(project: &Collection) {
    for (index_path, expected) in [
        (
            CLAUDE_INDEX,
            json!({
                "metadata": {"description": "Review and helper plugins.", "version": "2.3.4"},
                "name": "fixture-market", "owner": {"name": "Fixture"},
                "plugins": [
                    {"description": "Reviews files.", "name": "helper", "source": "./plugins/helper", "version": "1.0.0"},
                    {"category": "Development / QA (internal)", "description": "Reviews files.", "name": "review", "source": "./plugins/review", "version": "1.0.0"}
                ]
            }),
        ),
        (
            CODEX_INDEX,
            json!({
                "name": "fixture-market", "owner": {"name": "Fixture"},
                "plugins": [
                    {"description": "Reviews files.", "name": "helper", "source": {"path": "./plugins/helper", "source": "local"}, "version": "1.0.0"},
                    {"category": "Developer Tools", "description": "Reviews files.", "name": "review", "source": {"path": "./plugins/review", "source": "local"}, "version": "1.0.0"}
                ]
            }),
        ),
    ] {
        assert_eq!(project.json(index_path), expected, "{index_path}");
    }
}

fn assert_invalid_dotted_ipv4(host: &str, field: &str, metadata: &str, manifest: &str) {
    let project = Collection::new(host, "");
    project.plugin("review", metadata, true);
    let mut failures = Vec::new();
    for command in ["build", "lint"] {
        let outcome = project.run(command, &[]);
        let diagnostics = log(&outcome);
        if outcome.status.success()
            || !diagnostics.lines().any(|line| {
                line.contains("error[WLP006 manifest-value]")
                    && line.contains(host)
                    && line.contains("review")
                    && line.contains(field)
            })
        {
            failures.push(format!("{command} accepted {host} {field}: {diagnostics}"));
        }
        if command == "build" && project.out(manifest).exists() {
            failures.push(format!("{command} wrote invalid manifest {manifest}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn authored_metadata_emits_exact_native_manifest_and_index_objects() {
    let project = Collection(Scratch::new());
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/port_manifest_metadata");
    materialize(&project.0, &inventory(&fixture));

    approved(&project.run("build", &[]));
    assert_eq!(
        project.json(CLAUDE_MANIFEST),
        json!({
            "author": {"name": "Fixture"},
            "dependencies": ["helper"],
            "description": "Reviews files.",
            "displayName": "Review Toolkit",
            "documentationUrl": "https://example.com/handbook",
            "icon": "./.claude-plugin/icon.png",
            "name": "review",
            "privacyPolicyUrl": "https://example.com/privacy",
            "supportUrl": "https://example.com/help",
            "termsOfServiceUrl": "https://example.com/terms",
            "version": "1.0.0"
        })
    );
    assert_eq!(
        project.json(CODEX_MANIFEST),
        json!({
            "author": {"name": "Fixture"},
            "description": "Reviews files.",
            "interface": {
                "brandColor": "#7a2bFC",
                "capabilities": ["Read", "Write"],
                "category": "Developer Tools",
                "defaultPrompt": ["  Check\tthis\u{a0}change.  ", "Summarize findings."],
                "developerName": "Toolkit Team",
                "displayName": "Review Toolkit",
                "longDescription": "Review a change and summarize the findings.",
                "privacyPolicyURL": "https://example.com/privacy",
                "shortDescription": "Review a change.",
                "termsOfServiceURL": "https://example.com/terms",
                "websiteURL": "https://example.com/toolkit"
            },
            "name": "review",
            "version": "1.0.0"
        })
    );
    assert_native_indexes(&project);
    assert_eq!(
        project.bytes("claude-code/plugins/review/.claude-plugin/icon.png"),
        fs::read(fixture.join("plugins/review/icon.png")).unwrap()
    );
    assert!(!project.out(CODEX_ROOT_MANIFEST).exists());
    let lint = approved(&project.run("lint", &[]));
    assert!(
        lint.lines().any(|line| line.contains("WLP018")
            && line.contains("1.0.0")
            && line.contains("2.3.4")),
        "{lint}"
    );
}

#[test]
fn absent_metadata_leaves_legacy_manifest_and_index_bytes_unchanged() {
    let project = Collection::new("claude-code, codex", "");
    project.plugin("review", "", true);
    approved(&project.run("build", &[]));

    let manifest = br#"{
  "author": {
    "name": "Fixture"
  },
  "description": "Reviews files.",
  "name": "review",
  "version": "1.0.0"
}"#;
    assert_eq!(project.bytes(CLAUDE_MANIFEST), manifest);
    assert_eq!(project.bytes(CODEX_MANIFEST), manifest);
    for (path, source) in [
        (CLAUDE_INDEX, r#""./plugins/review""#.to_owned()),
        (
            CODEX_INDEX,
            "{\n        \"path\": \"./plugins/review\",\n        \"source\": \"local\"\n      }"
                .to_owned(),
        ),
    ] {
        let index = format!(
            r#"{{
  "name": "fixture-market",
  "owner": {{
    "name": "Fixture"
  }},
  "plugins": [
    {{
      "description": "Reviews files.",
      "name": "review",
      "source": {source},
      "version": "1.0.0"
    }}
  ]
}}"#
        );
        assert_eq!(project.bytes(path), index.as_bytes(), "{path}");
    }
}

#[test]
fn three_prompts_at_normalized_unicode_boundaries_keep_their_authored_bytes() {
    let max = format!("  {}\t\n\u{2003}😀  ", "😀".repeat(510));
    let prompts = [" é ", max.as_str(), "Summarize."];
    let project = Collection::new("codex", "");
    project.plugin("review", &prompt_yaml(&prompts), true);
    approved(&project.run("build", &[]));
    assert_eq!(
        project.json(CODEX_MANIFEST)["interface"],
        json!({"defaultPrompt": prompts})
    );
    let published = project.json(CODEX_MANIFEST);
    let displayed: Vec<_> = published["interface"]["defaultPrompt"]
        .as_array()
        .unwrap()
        .iter()
        .map(|prompt| {
            prompt
                .as_str()
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert_eq!(
        displayed,
        [
            "é".to_owned(),
            format!("{} 😀", "😀".repeat(510)),
            "Summarize.".to_owned()
        ]
    );
    assert_eq!(displayed[1].chars().count(), 512);
    assert!(
        project.json(CODEX_INDEX)["plugins"][0]
            .get("category")
            .is_none()
    );
}

#[test]
fn invalid_typed_metadata_values_fail_with_field_diagnostics() {
    for (host, key, value) in [
        ("claude-code", "display_name", "''"),
        ("claude-code", "category", "''"),
        ("claude-code", "documentation_url", "http://example.com"),
        ("claude-code", "support_url", "http://example.com"),
        ("claude-code", "support_url", "'https://'"),
        ("claude-code", "privacy_policy_url", "http://example.com"),
        ("claude-code", "terms_of_service_url", "http://example.com"),
        ("codex", "brand_color", "red"),
        ("codex", "website_url", "http://example.com"),
    ] {
        let field = format!("{key}: {value}");
        let metadata = if host == "codex" {
            interface_yaml(&field)
        } else {
            field + "\n"
        };
        let project = Collection::new(host, "");
        project.plugin("review", &metadata, true);
        assert_invalid_value(&project, host, &["review", key]);
    }
    let project = Collection::new("claude-code", "  version: '1.0'\n");
    project.plugin("review", "", true);
    assert_invalid_value(&project, "claude-code", &["marketplace", "version"]);
}

#[test]
fn malformed_https_hosts_are_rejected_in_manifest_metadata() {
    let mut failures = Vec::new();
    for (host, key, value) in [
        (
            "claude-code",
            "documentation_url",
            "https://<docs-host>/handbook",
        ),
        ("claude-code", "support_url", "https://support|host/help"),
        (
            "claude-code",
            "privacy_policy_url",
            "https://private%ZZhost/privacy",
        ),
        (
            "claude-code",
            "terms_of_service_url",
            "https://terms^host/terms",
        ),
        ("codex", "website_url", "https://<plugin-host>/toolkit"),
        ("codex", "website_url", "https://[not-ipv6]/toolkit"),
        ("codex", "website_url", "https://example.com:65536/toolkit"),
    ] {
        let project = Collection::new(host, "");
        let field = format!("{key}: {}", json!(value));
        let metadata = if host == "codex" {
            interface_yaml(&field)
        } else {
            field + "\n"
        };
        project.plugin("review", &metadata, true);
        let outcome = project.run("build", &[]);
        let diagnostics = log(&outcome);
        if outcome.status.success()
            || project.out(host).exists()
            || !diagnostics.lines().any(|line| {
                line.contains("error[WLP006 manifest-value]")
                    && line.contains(host)
                    && line.contains("review")
                    && line.contains(key)
            })
        {
            failures.push(format!("{host} {key} {value}: {diagnostics}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn malformed_dotted_ipv4_in_shared_metadata_is_rejected_by_build_and_lint() {
    assert_invalid_dotted_ipv4(
        "claude-code",
        "documentation_url",
        "documentation_url: 'https://192.168.1.256/handbook'\n",
        CLAUDE_MANIFEST,
    );
}

#[test]
fn malformed_dotted_ipv4_in_codex_website_is_rejected_by_build_and_lint() {
    assert_invalid_dotted_ipv4(
        "codex",
        "website_url",
        &interface_yaml("website_url: 'https://192.168.1.256:8443/toolkit'"),
        CODEX_MANIFEST,
    );
}
