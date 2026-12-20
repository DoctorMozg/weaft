//! Source and native package metadata through the public compiler.
#[expect(dead_code, reason = "this suite uses only part of the shared fixture")]
mod zip_support;

use assert_cmd::Command;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Output;
use zip_support::files::{Scratch, inventory, materialize, write};
use zip_support::{read_stored_zip, weaft};

const META: &str = "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n";
const SKILL: &str = "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n";
const MARKET: &str = "marketplace:\n  name: fixture-market\n  owner: {name: Fixture}\n";
const MARKET_META: &str = "  description: Review and helper plugins.\n  version: 2.3.4\n";
const CLAUDE_MANIFEST: &str = "claude-code/plugins/review/.claude-plugin/plugin.json";
const CLAUDE_INDEX: &str = "claude-code/.claude-plugin/marketplace.json";
const CODEX_MANIFEST: &str = "codex/plugins/review/.codex-plugin/plugin.json";
const CODEX_INDEX: &str = "codex/.agents/plugins/marketplace.json";
const CURSOR_INDEX: &str = "cursor/.cursor-plugin/marketplace.json";
const CODEX_ROOT_MANIFEST: &str = "codex/plugins/review/plugin.json";
const CODEX_SOURCEMAP: &str = ".weaft/codex.sourcemap.json";
const CLAUDE_HELPER_MANIFEST: &str = "claude-code/plugins/helper/.claude-plugin/plugin.json";
const CODEX_HELPER_MANIFEST: &str = "codex/plugins/helper/.codex-plugin/plugin.json";

struct Collection(Scratch);

impl Collection {
    fn new(hosts: &str, market_metadata: &str) -> Self {
        let project = Self(Scratch::new());
        project.write(
            "weaft.yaml",
            format!(
                "name: manifest-fixture\nversion: 0.1.0\ntargets: {{supported: [{hosts}]}}\nplugins_dir: plugins\n{MARKET}{market_metadata}"
            ),
        );
        project
    }

    fn plugin(&self, name: &str, metadata: &str, with_skill: bool) {
        self.write(
            &format!("plugins/{name}/plugin.yaml"),
            format!("{META}{metadata}"),
        );
        if with_skill {
            self.write(
                &format!("plugins/{name}/skills/{name}/SKILL.md"),
                SKILL.replace("name: review", &format!("name: {name}")),
            );
        }
    }

    fn write(&self, path: &str, contents: impl AsRef<[u8]>) {
        write(&self.0.0.join(path), contents);
    }

    fn out(&self, path: &str) -> std::path::PathBuf {
        self.0.0.join("out").join(path)
    }

    fn bytes(&self, path: &str) -> Vec<u8> {
        fs::read(self.out(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn json(&self, path: &str) -> Value {
        serde_json::from_slice(&self.bytes(path)).unwrap()
    }

    fn cmd(&self, command: &str) -> Command {
        let mut cmd = weaft();
        cmd.current_dir(&self.0.0)
            .args([command, "--manifest-path", "weaft.yaml"]);
        if command == "build" {
            cmd.args(["--out", "out"]);
        }
        cmd
    }

    fn run(&self, command: &str, args: &[&str]) -> Output {
        self.cmd(command).args(args).output().unwrap()
    }
}

fn log(run: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&run.stderr).replace('\\', "/"),
        String::from_utf8_lossy(&run.stdout)
    )
}

fn approved(run: &Output) -> String {
    let diagnostics = log(run);
    assert!(run.status.success(), "{diagnostics}");
    diagnostics
}

#[test]
fn authored_metadata_emits_exact_native_manifest_and_index_objects() {
    let project = Collection(Scratch::new());
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/port_manifest_metadata");
    materialize(&project.0.0, &inventory(&fixture));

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

fn interface_yaml(field: &str) -> String {
    format!("targets:\n  codex:\n    interface:\n      {field}\n")
}

fn prompt_yaml(prompts: &[&str]) -> String {
    interface_yaml(&format!("default_prompt: {}", json!(prompts)))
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

fn assert_invalid_value(project: &Collection, host: &str, fragments: &[&str]) -> String {
    let outcome = project.run("build", &["--target", host]);
    let diagnostics = log(&outcome);
    assert!(!outcome.status.success(), "{host}: {diagnostics}");
    assert!(
        diagnostics
            .lines()
            .any(|line| line.contains("error[WLP006 manifest-value]")
                && line.contains(host)
                && fragments.iter().all(|fragment| line.contains(fragment))),
        "{host} {fragments:?}: {diagnostics}"
    );
    assert!(!project.out(host).exists(), "{diagnostics}");
    diagnostics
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

const PACKAGE_METADATA: &str = "\
category: development
dependencies: [helper]
display_name: Review Toolkit
documentation_url: https://example.com/handbook
privacy_policy_url: https://example.com/privacy
support_url: https://example.com/help
terms_of_service_url: https://example.com/terms
";
const DROP_LINE: &str = "[WLP023 manifest-metadata-skipped]";
const PLACEMENT_LINE: &str = "[WLP022 plugin-files-skipped]";
const CODEX_DROPS: &[&str] = &[
    "category",
    "dependencies",
    "documentation_url",
    "support_url",
];
const CURSOR_AND_OPENCODE_DROPS: &[&str] = &[
    "category",
    "dependencies",
    "display_name",
    "documentation_url",
    "privacy_policy_url",
    "support_url",
    "terms_of_service_url",
];
const INDEX_FIELDS: &[&str] = &["marketplace.description", "marketplace.version"];

fn drop_fixture() -> Collection {
    let project = Collection::new(
        "claude-code, codex, cursor, opencode, antigravity, pi, agents-md",
        MARKET_META,
    );
    for name in ["zulu", "alpha"] {
        project.plugin(name, PACKAGE_METADATA, true);
    }
    project.plugin("helper", "", true);
    project.plugin(
        "excluded",
        &format!("{PACKAGE_METADATA}targets: {{supported: [claude-code]}}\n"),
        true,
    );
    project.plugin("icon-only", PACKAGE_METADATA, false);
    project.write("plugins/icon-only/icon.svg", "<svg/>");
    project.write(
        "plugins/alpha/icon.SVG",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
    );
    project.write("plugins/alpha/README.md", "# Review toolkit\n");
    project
}

fn assert_affected_plugins(line: &str, plugins: &[&str]) {
    let positions: Vec<_> = plugins
        .iter()
        .map(|name| {
            line.find(&format!("`{name}`"))
                .unwrap_or_else(|| panic!("missing {name}: {line}"))
        })
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{line}");
    for name in ["alpha", "zulu", "excluded", "icon-only", "helper"] {
        if !plugins.contains(&name) {
            assert!(!line.contains(&format!("`{name}`")), "{line}");
        }
    }
}

fn assert_drops(diagnostics: &str, hosts: &[&str], indexes: bool, plugins: &[&str]) {
    let notices: Vec<_> = diagnostics
        .lines()
        .filter(|line| line.contains(DROP_LINE))
        .collect();
    let mut expected = 0;
    for host in hosts {
        let expected_fields = match *host {
            "codex" => CODEX_DROPS,
            "cursor" | "opencode" => CURSOR_AND_OPENCODE_DROPS,
            _ => panic!("unexpected test host {host}"),
        };
        let package_notices: Vec<_> = notices
            .iter()
            .copied()
            .filter(|line| {
                line.contains(host) && !INDEX_FIELDS.iter().any(|field| line.contains(field))
            })
            .collect();
        assert_eq!(
            package_notices.len(),
            expected_fields.len(),
            "{host}: {diagnostics}"
        );
        for (line, field) in package_notices.into_iter().zip(expected_fields) {
            assert!(
                line.starts_with("warning") && line.contains(&format!("`{field}`")),
                "{host} expected {field}: {line}"
            );
            assert_affected_plugins(line, plugins);
            if *field == "category" && *host == "codex" {
                let next_line = diagnostics
                    .lines()
                    .skip_while(|entry| *entry != line)
                    .nth(1)
                    .unwrap_or_default();
                assert!(
                    line.contains("targets.codex.interface.category")
                        || (next_line.trim_start().starts_with("help:")
                            && next_line.contains("targets.codex.interface.category")),
                    "{diagnostics}"
                );
            }
            expected += 1;
        }
        if indexes && ["codex", "cursor"].contains(host) {
            for field in INDEX_FIELDS {
                assert_eq!(
                    notices
                        .iter()
                        .filter(|line| line.contains(host) && line.contains(field))
                        .count(),
                    1,
                    "{host} {field}: {diagnostics}"
                );
                expected += 1;
            }
        }
    }
    assert_eq!(notices.len(), expected, "{diagnostics}");
}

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
    materialize(&extracted.0, &zip);
    assert_eq!(inventory(&extracted.0), inventory(&project.out("codex")));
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

#[test]
fn plugin_filter_keeps_package_warnings_and_omits_index_warnings() {
    let project = drop_fixture();
    for (command, args, hosts) in [
        (
            "build",
            &["--target", "codex", "--plugin", "alpha"][..],
            &["codex"][..],
        ),
        (
            "preview",
            &["--target", "codex", "--plugin", "alpha"][..],
            &["codex"][..],
        ),
        (
            "lint",
            &["--plugin", "alpha"][..],
            &["codex", "cursor", "opencode"][..],
        ),
    ] {
        let result = approved(&project.run(command, args));
        assert_drops(&result, hosts, false, &["alpha"]);
        if command == "preview" {
            assert!(
                !result.contains(".agents/plugins/marketplace.json"),
                "{result}"
            );
        }
    }
    assert!(!project.out(CODEX_INDEX).exists());
    assert!(
        project
            .out("codex/plugins/alpha/.codex-plugin/plugin.json")
            .is_file()
    );
    assert!(!project.out("codex/plugins/zulu").exists());
}

#[test]
fn inactive_antigravity_and_unpackageable_hosts_keep_valid_public_outputs() {
    let project = drop_fixture();
    let result = approved(&project.run("build", &[]));
    for line in result
        .lines()
        .filter(|line| line.contains(DROP_LINE) || line.contains(PLACEMENT_LINE))
    {
        for host in ["antigravity", "agents-md", "pi"] {
            assert!(!line.contains(&format!("`{host}`")), "{line}");
        }
    }
    assert!(!project.out("antigravity/plugin.json").exists());
    assert!(!project.out("antigravity/plugins").exists());
    assert!(!project.out("pi/plugins").exists());

    let flat = Collection(Scratch::new());
    flat.write(
        "weaft.yaml",
        "name: flat-control\nversion: 1.0.0\ntargets: {supported: [antigravity, pi]}\n",
    );
    flat.write("skills/review/SKILL.md", SKILL);
    approved(&flat.run("build", &[]));
    assert!(
        !project
            .out("antigravity/.agents/skills/alpha/SKILL.md")
            .exists()
    );
    assert!(!project.out("pi/.pi/skills/alpha/SKILL.md").exists());
    for path in [
        "antigravity/.agents/skills/review/SKILL.md",
        "pi/.pi/skills/review/SKILL.md",
    ] {
        let emitted = String::from_utf8(flat.bytes(path)).unwrap();
        assert!(emitted.contains("Review files."), "{path}: {emitted}");
    }
}

#[test]
fn legacy_codex_hook_pointer_tracks_the_generated_hook_inventory() {
    let project = Collection::new("claude-code, codex", "");
    for (name, source) in [
        (
            "review",
            include_str!("fixtures/port_codex_roles/hook-prerequisites/valid.json"),
        ),
        (
            "withdrawn",
            include_str!("fixtures/port_codex_roles/hook-prerequisites/withdrawn.json"),
        ),
    ] {
        project.plugin(name, "", true);
        project.write(&format!("plugins/{name}/hooks/hooks.json"), source);
        project.write(
            &format!("plugins/{name}/scripts/inert.sh"),
            "#!/bin/sh\nexit 0\n",
        );
    }
    project.plugin("hookless", "", true);
    approved(&project.run("build", &[]));
    for name in ["review", "withdrawn", "hookless"] {
        for (host, manifest_dir, emits_hooks) in [
            ("claude-code", ".claude-plugin", name != "hookless"),
            ("codex", ".codex-plugin", name == "review"),
        ] {
            let package = format!("{host}/plugins/{name}");
            let manifest = project.json(&format!("{package}/{manifest_dir}/plugin.json"));
            let output = project.out(&format!("{package}/hooks/hooks.json"));
            assert_eq!(output.is_file(), emits_hooks, "{package}");
            if host == "codex" && emits_hooks {
                assert_eq!(manifest["hooks"], "./hooks/hooks.json");
            } else {
                assert!(manifest.get("hooks").is_none(), "{package}: {manifest}");
            }
        }
    }
}

fn assert_competitor_withholds_codex(plant: impl FnOnce(&Path), retained: impl FnOnce(&Path)) {
    let project = Collection::new("codex, claude-code", "");
    project.plugin("review", "", true);
    approved(&project.run("build", &["--sourcemap"]));
    let prior =
        [CODEX_MANIFEST, CODEX_INDEX, CODEX_SOURCEMAP].map(|path| (path, project.bytes(path)));
    let competitor = project.out(CODEX_ROOT_MANIFEST);
    plant(&competitor);
    project.write("plugins/review/plugin.yaml", META.replace("1.0.0", "1.1.0"));
    let result = project.run("build", &["--sourcemap"]);
    let log = log(&result);
    assert!(!result.status.success(), "{log}");
    assert_eq!(
        codex_manifest_conflicts(&log),
        ["plugins/review/plugin.json"],
        "{log}"
    );
    for (path, bytes) in prior {
        assert_eq!(project.bytes(path), bytes, "{path}");
    }
    retained(&competitor);
    assert_eq!(project.json(CLAUDE_MANIFEST)["version"], "1.1.0");
}

#[test]
fn competing_codex_root_manifest_withholds_host_and_retains_prior_generation() {
    let competing =
        br#"{"$schema":"https://agent-plugins.org/schemas/v1/plugin.schema.json","name":"review"}"#;
    assert_competitor_withholds_codex(
        |path| fs::write(path, competing).unwrap(),
        |path| assert_eq!(fs::read(path).unwrap(), competing),
    );
}

#[test]
fn competing_codex_root_directory_withholds_host_and_retains_prior_generation() {
    assert_competitor_withholds_codex(
        |path| write(&path.join("keep.txt"), b"intact"),
        |path| assert_eq!(fs::read(path.join("keep.txt")).unwrap(), b"intact"),
    );
}

#[cfg(unix)]
#[test]
fn competing_dangling_codex_root_symlink_withholds_host_and_retains_prior_generation() {
    use std::os::unix::fs::symlink;
    let target = Path::new("missing.json");
    assert_competitor_withholds_codex(
        |path| symlink(target, path).unwrap(),
        |path| assert_eq!(fs::read_link(path).unwrap(), target),
    );
}

fn withdrawn_codex_package(plant: impl FnOnce(&Path)) -> Collection {
    let project = Collection::new("codex, claude-code", "");
    for name in ["review", "helper"] {
        project.plugin(name, "", true);
    }
    approved(&project.run("build", &["--sourcemap"]));
    assert!(project.out(CODEX_MANIFEST).is_file());
    plant(&project.out(CODEX_ROOT_MANIFEST));
    project.write("out/codex/plugins/review/local-notes.txt", "local notes\n");
    fs::rename(
        project.0.0.join("plugins/review"),
        project.0.0.join("withdrawn-review"),
    )
    .unwrap();
    project.write("plugins/helper/plugin.yaml", META.replace("1.0.0", "1.1.0"));
    project
}

const COMPETING_REVIEW: &[u8] =
    br#"{"$schema":"https://agent-plugins.org/schemas/v1/plugin.schema.json","name":"review"}"#;

fn codex_manifest_conflicts(diagnostics: &str) -> Vec<&str> {
    diagnostics
        .lines()
        .filter(|line| line.contains("[WLP002 "))
        .map(|line| {
            line.split_once("codex: `")
                .and_then(|(_, message)| message.split_once("` conflicts with"))
                .map_or(line, |(path, _)| path)
        })
        .collect()
}

fn assert_full_codex_rebuild_after_withdrawal(plant: impl FnOnce(&Path)) {
    let project = withdrawn_codex_package(plant);
    let prior = inventory(&project.out("codex"));
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);

    let fresh = weaft()
        .current_dir(&project.0.0)
        .args([
            "build",
            "--manifest-path",
            "weaft.yaml",
            "--target",
            "codex",
            "--out",
            "fresh",
        ])
        .output()
        .unwrap();
    approved(&fresh);
    let fresh_host = project.0.0.join("fresh/codex");
    assert!(!fresh_host.join("plugins/review").exists());

    let outcome = project.run("build", &["--sourcemap"]);
    let diagnostics = log(&outcome);
    assert!(!outcome.status.success(), "{diagnostics}");
    assert_eq!(
        codex_manifest_conflicts(&diagnostics),
        ["plugins/review/plugin.json"],
        "{diagnostics}"
    );
    assert_eq!(
        project.json(CLAUDE_HELPER_MANIFEST)["version"],
        "1.1.0",
        "{diagnostics}"
    );
    assert_eq!(inventory(&project.out("codex")), prior);
    assert_eq!(project.bytes(CODEX_SOURCEMAP), prior_sourcemap);
}

#[test]
fn full_codex_rebuild_does_not_leave_withdrawn_competing_file_active() {
    assert_full_codex_rebuild_after_withdrawal(|path| fs::write(path, COMPETING_REVIEW).unwrap());
}

#[test]
fn full_codex_rebuild_checks_withdrawn_competing_directory() {
    assert_full_codex_rebuild_after_withdrawal(|path| write(&path.join("keep.txt"), b"intact"));
}

fn codex_rebuild_with_metadata_warning(plant: impl FnOnce(&Path)) -> Collection {
    let project = withdrawn_codex_package(plant);
    project.write(
        "plugins/helper/plugin.yaml",
        format!(
            "{}documentation_url: https://example.com/docs\n",
            META.replace("1.0.0", "1.1.0")
        ),
    );
    project
}

fn codex_helper_metadata_warnings(diagnostics: &str) -> usize {
    diagnostics
        .lines()
        .filter(|line| {
            line.starts_with("warning")
                && line.contains(DROP_LINE)
                && line.contains("`codex`")
                && line.contains("`documentation_url`")
                && line.contains("`helper`")
        })
        .count()
}

#[cfg(unix)]
fn assert_codex_inspection_error(diagnostics: &str, operation_and_path: &str) {
    assert!(
        diagnostics.split("\n\n").any(|diagnostics| {
            diagnostics
                .to_ascii_lowercase()
                .contains("too many levels of symbolic links")
                && diagnostics.lines().any(|line| {
                    !line.contains("[WLP002 ")
                        && line
                            .split_once(operation_and_path)
                            .is_some_and(|(_, suffix)| {
                                suffix.trim_end().is_empty() || suffix.starts_with([':', '`'])
                            })
                })
        }),
        "missing loop error at {operation_and_path}: {diagnostics}"
    );
}

#[cfg(unix)]
#[test]
fn failed_codex_entry_inspection_preserves_conflicts_warnings_and_other_hosts() {
    use std::os::unix::fs::symlink;

    let project =
        codex_rebuild_with_metadata_warning(|path| fs::write(path, COMPETING_REVIEW).unwrap());
    project.write("out/codex/plugins/zzzz/plugin.json", b"{}\n");
    let prior = inventory(&project.out("codex"));
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);
    let entry = project.out("codex/plugins/zzz");
    symlink("zzz", &entry).unwrap();

    let outcome = project.run("build", &["--sourcemap"]);
    let diagnostics = log(&outcome);
    assert!(!outcome.status.success(), "{diagnostics}");
    assert_codex_inspection_error(
        &diagnostics,
        "checking Codex package manifest out/codex/plugins/zzz/plugin.json",
    );
    assert_eq!(fs::read_link(&entry).unwrap(), Path::new("zzz"));
    fs::remove_file(entry).unwrap();
    assert_eq!(inventory(&project.out("codex")), prior, "{diagnostics}");
    assert_eq!(
        project.bytes(CODEX_SOURCEMAP),
        prior_sourcemap,
        "{diagnostics}"
    );
    assert_eq!(
        (
            codex_manifest_conflicts(&diagnostics).as_slice(),
            codex_helper_metadata_warnings(&diagnostics),
            project.json(CLAUDE_HELPER_MANIFEST)["version"].as_str(),
        ),
        (
            &["plugins/review/plugin.json", "plugins/zzzz/plugin.json"][..],
            1,
            Some("1.1.0"),
        ),
        "{diagnostics}"
    );
}

#[cfg(unix)]
#[test]
fn failed_codex_package_listing_preserves_warnings_and_other_hosts() {
    use std::os::unix::fs::symlink;

    let project = codex_rebuild_with_metadata_warning(|_| {});
    let prior = inventory(&project.out("codex"));
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);
    let packages = project.out("codex/plugins");
    let saved_packages = project.out("codex/retained-packages");
    fs::rename(&packages, &saved_packages).unwrap();
    symlink("plugins", &packages).unwrap();

    let outcome = project.run("build", &["--sourcemap"]);
    let diagnostics = log(&outcome);
    assert!(!outcome.status.success(), "{diagnostics}");
    assert_codex_inspection_error(
        &diagnostics,
        "listing retained Codex packages in out/codex/plugins",
    );
    assert_eq!(fs::read_link(&packages).unwrap(), Path::new("plugins"));
    fs::remove_file(&packages).unwrap();
    fs::rename(saved_packages, packages).unwrap();
    assert_eq!(inventory(&project.out("codex")), prior, "{diagnostics}");
    assert_eq!(
        project.bytes(CODEX_SOURCEMAP),
        prior_sourcemap,
        "{diagnostics}"
    );
    assert_eq!(
        (
            codex_manifest_conflicts(&diagnostics).as_slice(),
            codex_helper_metadata_warnings(&diagnostics),
            project.json(CLAUDE_HELPER_MANIFEST)["version"].as_str(),
        ),
        (&[][..], 1, Some("1.1.0")),
        "{diagnostics}"
    );
}

#[cfg(unix)]
fn codex_destination_inspection_reported(diagnostics: &str, path: &str, reason: &str) -> bool {
    let output_path = format!("out/{path}");
    diagnostics.split("\n\n").any(|diagnostic| {
        diagnostic.to_ascii_lowercase().contains(reason)
            && diagnostic.lines().any(|line| {
                let line = line.trim_start();
                let error = line
                    .strip_prefix("× ")
                    .or_else(|| line.strip_prefix("error: "));
                let Some((operation, suffix)) =
                    error.and_then(|message| message.split_once(&output_path))
                else {
                    return false;
                };
                operation.ends_with([' ', '`'])
                    && ["checking ", "listing ", "inspecting ", "dangling "]
                        .iter()
                        .any(|&prefix| operation.starts_with(prefix))
                    && (suffix.trim_end().is_empty() || suffix.starts_with([':', '`']))
            })
    })
}

#[cfg(unix)]
#[derive(Clone, Copy, Debug)]
enum DirectoryBlocker {
    DanglingLink,
    LinkThroughFile,
    LinkToFile,
    File,
}

#[cfg(unix)]
impl DirectoryBlocker {
    fn plant(self, destination: &Path) -> Option<std::path::PathBuf> {
        use std::io::ErrorKind;
        use std::os::unix::fs::symlink;

        const BLOCKER: &[u8] = b"do not overwrite";
        if matches!(self, Self::File) {
            fs::write(destination, BLOCKER).unwrap();
            return None;
        }
        let parent = destination.parent().unwrap();
        let target = match self {
            Self::DanglingLink => "missing-directory",
            Self::LinkThroughFile => "blocker/missing-directory",
            Self::LinkToFile => "blocker",
            Self::File => unreachable!(),
        };
        if !matches!(self, Self::DanglingLink) {
            fs::write(parent.join("blocker"), BLOCKER).unwrap();
        }
        symlink(target, destination).unwrap();
        match self {
            Self::DanglingLink => {
                assert_eq!(
                    fs::metadata(destination).unwrap_err().kind(),
                    ErrorKind::NotFound
                );
            },
            Self::LinkThroughFile => {
                assert_eq!(
                    fs::metadata(destination).unwrap_err().kind(),
                    ErrorKind::NotADirectory
                );
            },
            Self::LinkToFile => assert!(fs::metadata(destination).unwrap().is_file()),
            Self::File => unreachable!(),
        }
        Some(target.into())
    }

    fn check_and_remove(self, destination: &Path, target: Option<std::path::PathBuf>) {
        let intact = match target {
            Some(target) => {
                assert_eq!(fs::read_link(destination).unwrap(), target);
                if matches!(self, DirectoryBlocker::DanglingLink) {
                    !destination.with_file_name(target).exists()
                } else {
                    fs::read(destination.with_file_name("blocker")).unwrap() == b"do not overwrite"
                }
            },
            None => fs::read(destination).unwrap() == b"do not overwrite",
        };
        // Inventory reads file contents. Remove the checked blocker and its sentinel first.
        fs::remove_file(destination).unwrap();
        if matches!(
            self,
            DirectoryBlocker::LinkThroughFile | DirectoryBlocker::LinkToFile
        ) {
            fs::remove_file(destination.with_file_name("blocker")).unwrap();
        }
        assert!(intact, "{} was modified", destination.display());
    }

    fn reason(self) -> &'static str {
        match self {
            Self::DanglingLink => "no such file or directory",
            _ => "not a directory",
        }
    }
}

#[cfg(unix)]
fn assert_blocked_codex_destination(path: &str, blocker: DirectoryBlocker, filtered: bool) {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    let destination = project.out(path);
    write(&destination.join("local-notes.txt"), b"retained output\n");
    let saved = project.0.0.join("retained-codex");
    let prior_saved = inventory(&destination);
    let prior_index = project.bytes(CODEX_INDEX);
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);
    fs::rename(&destination, &saved).unwrap();
    let codex = project.out("codex");
    let codex_present = path != "codex";
    let prior_inventory = codex_present.then(|| inventory(&codex));
    let target = blocker.plant(&destination);
    if filtered {
        restrict_helper_to_claude(&project);
    }

    let args: &[&str] = if filtered {
        &["--plugin", "helper"]
    } else {
        &["--sourcemap"]
    };
    let outcome = project.run("build", args);
    let diagnostics = log(&outcome);
    blocker.check_and_remove(&destination, target);
    let index = if codex_present {
        project.bytes(CODEX_INDEX)
    } else {
        fs::read(saved.join(CODEX_INDEX.strip_prefix("codex/").unwrap())).unwrap()
    };
    assert_eq!(outcome.status.code(), Some(1), "{diagnostics}");
    assert_eq!(index, prior_index, "{diagnostics}");
    assert_eq!(
        codex_present.then(|| inventory(&codex)),
        prior_inventory,
        "{diagnostics}"
    );
    assert_eq!(inventory(&saved), prior_saved, "{diagnostics}");
    assert!(
        codex_manifest_conflicts(&diagnostics).is_empty(),
        "{diagnostics}"
    );
    assert_eq!(
        (
            codex_destination_inspection_reported(&diagnostics, path, blocker.reason()),
            codex_helper_metadata_warnings(&diagnostics),
            fs::read(project.out(CODEX_SOURCEMAP)).ok() == Some(prior_sourcemap),
            project.json(CLAUDE_HELPER_MANIFEST)["version"].as_str(),
        ),
        (true, usize::from(!filtered), true, Some("1.1.0")),
        "{path} ({blocker:?}): inspection, WLP023 count, preserved sidecar, Claude version\n{diagnostics}"
    );
}

#[cfg(unix)]
macro_rules! blocked_codex_directory {
    ($test:ident, $path:literal, $blocker:ident) => {
        #[test]
        fn $test() {
            assert_blocked_codex_destination($path, DirectoryBlocker::$blocker, false);
        }
    };
}

#[cfg(unix)]
mod blocked_codex_directories {
    use super::*;

    blocked_codex_directory!(dangling_host, "codex", DanglingLink);
    blocked_codex_directory!(host_link_through_file, "codex", LinkThroughFile);
    blocked_codex_directory!(dangling_plugins, "codex/plugins", DanglingLink);
    blocked_codex_directory!(plugins_link_through_file, "codex/plugins", LinkThroughFile);
    blocked_codex_directory!(dangling_package, "codex/plugins/helper", DanglingLink);
    blocked_codex_directory!(
        package_link_through_file,
        "codex/plugins/helper",
        LinkThroughFile
    );
    blocked_codex_directory!(package_link_to_file, "codex/plugins/helper", LinkToFile);
    blocked_codex_directory!(package_file, "codex/plugins/helper", File);

    #[test]
    fn filtered_package_link_through_file_without_staged_members() {
        assert_blocked_codex_destination(
            "codex/plugins/helper",
            DirectoryBlocker::LinkThroughFile,
            true,
        );
    }
}

fn restrict_helper_to_claude(project: &Collection) {
    project.write(
        "plugins/helper/plugin.yaml",
        format!(
            "{}targets: {{supported: [claude-code]}}\n",
            META.replace("1.0.0", "1.1.0")
        ),
    );
}

#[test]
fn filtered_codex_package_without_staged_members_stays_absent() {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    let destination = project.out("codex/plugins/helper");
    let saved = project.0.0.join("retained-codex");
    let prior_saved = inventory(&destination);
    fs::rename(&destination, &saved).unwrap();
    let prior = inventory(&project.out("codex"));
    assert!(project.out(CODEX_SOURCEMAP).is_file());
    restrict_helper_to_claude(&project);

    approved(&project.run("build", &["--plugin", "helper"]));
    assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");
    assert!(!destination.exists());
    assert_eq!(inventory(&project.out("codex")), prior);
    assert_eq!(inventory(&saved), prior_saved);
    assert_eq!(
        fs::symlink_metadata(project.out(CODEX_SOURCEMAP))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound,
    );
}

fn empty_codex_stage() -> Collection {
    let project = Collection::new("codex, claude-code", "");
    project.plugin("helper", "", true);
    approved(&project.run("build", &["--sourcemap"]));
    fs::rename(project.out("codex"), project.0.0.join("retained-codex")).unwrap();
    restrict_helper_to_claude(&project);
    project
}

#[cfg(unix)]
#[test]
fn dangling_codex_host_with_empty_stage_preserves_sidecar_and_other_host() {
    let project = empty_codex_stage();
    let host = project.out("codex");
    let blocker = DirectoryBlocker::DanglingLink;
    let target = blocker.plant(&host).unwrap();
    let saved = project.0.0.join("retained-codex");
    let prior_saved = inventory(&saved);
    assert!(
        saved
            .join(CODEX_INDEX.strip_prefix("codex/").unwrap())
            .is_file()
    );
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);
    let outcome = project.run("build", &["--sourcemap"]);
    let diagnostics = log(&outcome);
    assert_eq!(outcome.status.code(), Some(1), "{diagnostics}");
    assert_eq!(fs::read_link(&host).unwrap(), target);
    assert!(!host.with_file_name(target).exists());
    assert_eq!(inventory(&saved), prior_saved, "{diagnostics}");
    assert_eq!(
        (
            codex_destination_inspection_reported(&diagnostics, "codex", blocker.reason()),
            fs::read(project.out(CODEX_SOURCEMAP)).ok(),
            project.json(CLAUDE_HELPER_MANIFEST)["version"].as_str(),
        ),
        (true, Some(prior_sourcemap), Some("1.1.0")),
        "{diagnostics}"
    );
}

#[test]
fn absent_codex_host_is_created_with_empty_stage() {
    let project = empty_codex_stage();
    approved(&project.run("build", &["--sourcemap"]));
    assert!(project.out("codex").is_dir());
    assert!(!project.out("codex/plugins").exists());
    assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");
}

#[cfg(unix)]
#[test]
fn hookless_codex_rebuild_uses_resolved_package_directory_link() {
    use std::os::unix::fs::symlink;

    let project = codex_rebuild_with_metadata_warning(|_| {});
    let package = project.out("codex/plugins/helper");
    let saved = project.0.0.join("retained-codex");
    fs::rename(&package, &saved).unwrap();
    symlink(&saved, &package).unwrap();
    assert!(fs::metadata(&package).unwrap().is_dir());

    assert_successful_codex_rebuild(&project);
    assert_eq!(fs::read_link(&package).unwrap(), saved);
    let manifest: Value =
        serde_json::from_slice(&fs::read(saved.join(".codex-plugin/plugin.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["version"], "1.1.0");
}

fn assert_successful_codex_rebuild(project: &Collection) {
    use weaft_hosts::sourcemap::{SourceMap, fnv1a64_hex};

    let diagnostics = approved(&project.run("build", &["--sourcemap"]));
    assert!(
        codex_manifest_conflicts(&diagnostics).is_empty(),
        "{diagnostics}"
    );
    assert_eq!(
        codex_helper_metadata_warnings(&diagnostics),
        1,
        "{diagnostics}"
    );
    assert_eq!(project.json(CODEX_HELPER_MANIFEST)["version"], "1.1.0");
    assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");

    let index = project.json(CODEX_INDEX);
    let plugins = index["plugins"].as_array().expect("Codex index plugins");
    let [helper] = plugins.as_slice() else {
        panic!("expected only helper in the rebuilt Codex index: {index}");
    };
    assert_eq!(helper["name"], "helper");
    assert_eq!(helper["version"], "1.1.0");

    let sidecar = fs::read_to_string(project.out(CODEX_SOURCEMAP)).unwrap();
    let map = SourceMap::from_json(&sidecar).unwrap();
    let expected = [
        CODEX_INDEX,
        CODEX_HELPER_MANIFEST,
        "codex/plugins/helper/skills/helper/SKILL.md",
    ];
    assert_eq!(map.files.len(), expected.len(), "{sidecar}");
    for path in expected {
        let relative = path.strip_prefix("codex/").unwrap();
        let entry = map.files.iter().find(|file| file.path == relative);
        let hash = fnv1a64_hex(&project.bytes(path));
        assert_eq!(entry.map(|file| &file.fnv1a64), Some(&hash), "{sidecar}");
    }
}

#[test]
fn absent_codex_package_directories_allow_both_hosts_to_rebuild() {
    for path in ["codex", "codex/plugins", "codex/plugins/helper"] {
        let project = codex_rebuild_with_metadata_warning(|_| {});
        let destination = project.out(path);
        fs::rename(&destination, project.0.0.join("retained-codex")).unwrap();
        assert_eq!(
            fs::symlink_metadata(&destination).unwrap_err().kind(),
            std::io::ErrorKind::NotFound,
            "{path}"
        );

        assert_successful_codex_rebuild(&project);
        assert!(destination.is_dir(), "{path}");
    }
}

#[test]
fn ordinary_retained_codex_packages_allow_both_hosts_to_rebuild() {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    project.write("out/codex/plugins/local-notes.txt", b"retained output\n");
    let retained = project.out("codex/plugins/review");
    let prior_retained = inventory(&retained);

    assert_successful_codex_rebuild(&project);
    assert_eq!(inventory(&retained), prior_retained);
    assert_eq!(
        project.bytes("codex/plugins/local-notes.txt"),
        b"retained output\n"
    );
}

#[cfg(unix)]
#[test]
fn filtered_codex_build_and_zip_ignore_unrelated_unusable_retained_sibling() {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    let sibling = project.out("codex/plugins/unrelated");
    let target = DirectoryBlocker::LinkThroughFile.plant(&sibling).unwrap();

    approved(&project.run("build", &["--target", "codex", "--plugin", "helper"]));
    approved(&project.run("build", &["--target", "codex", "--zip"]));

    assert_eq!(project.json(CODEX_HELPER_MANIFEST)["version"], "1.1.0");
    assert_eq!(fs::read_link(&sibling).unwrap(), target);
    assert_eq!(
        fs::read(sibling.with_file_name("blocker")).unwrap(),
        b"do not overwrite"
    );
    let zip = read_stored_zip(&project.out("codex.zip"));
    assert!(!zip.keys().any(|path| path.starts_with("plugins/unrelated")));
}

#[test]
fn filtered_build_preserves_withdrawn_output_and_zip_uses_fresh_members() {
    let project = withdrawn_codex_package(|path| fs::write(path, COMPETING_REVIEW).unwrap());
    let withdrawn = project.out("codex/plugins/review");
    let prior = inventory(&withdrawn);
    approved(&project.run("build", &["--target", "codex", "--plugin", "helper"]));
    assert_eq!(inventory(&withdrawn), prior);
    assert_eq!(
        project.json("codex/plugins/helper/.codex-plugin/plugin.json")["version"],
        "1.1.0"
    );

    approved(&project.run("build", &["--target", "codex", "--zip"]));
    assert_eq!(inventory(&withdrawn), prior);
    let zip = read_stored_zip(&project.out("codex.zip"));
    assert!(!zip.keys().any(|path| path.starts_with("plugins/review")));
    assert_eq!(
        zip["plugins/helper/.codex-plugin/plugin.json"]
            .as_deref()
            .unwrap(),
        project.bytes("codex/plugins/helper/.codex-plugin/plugin.json")
    );
}

#[test]
fn dependency_loss_rule_can_be_suppressed_or_promoted_in_lint() {
    let project = Collection::new("codex", "");
    project.plugin("review", "dependencies: [helper]\n", true);
    project.plugin("helper", "", true);
    let default = approved(&project.run("lint", &["--strict"]));
    assert_eq!(
        default
            .lines()
            .filter(|line| line.starts_with("warning")
                && line.contains(DROP_LINE)
                && line.contains("codex")
                && line.contains("review")
                && line.contains("dependencies"))
            .count(),
        1,
        "{default}"
    );

    let source = fs::read_to_string(project.0.0.join("weaft.yaml")).unwrap();
    project.write(
        "weaft.yaml",
        format!("{source}lint: {{rules: {{WLP023: off}}}}\n"),
    );
    let suppressed = approved(&project.run("lint", &[]));
    assert!(!suppressed.contains(DROP_LINE), "{suppressed}");

    project.write(
        "weaft.yaml",
        format!("{source}lint: {{rules: {{WLP023: error}}}}\n"),
    );
    let promoted = project.run("lint", &[]);
    let diagnostics = log(&promoted);
    assert!(!promoted.status.success(), "{diagnostics}");
    assert_eq!(
        diagnostics
            .lines()
            .filter(|line| line.starts_with("error") && line.contains(DROP_LINE))
            .count(),
        1,
        "{diagnostics}"
    );
}

#[test]
fn withdrawn_regular_file_allows_both_hosts_to_rebuild() {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    let withdrawn = project.out("codex/plugins/review");
    fs::remove_dir_all(&withdrawn).unwrap();
    fs::write(&withdrawn, b"retained output").unwrap();

    assert_successful_codex_rebuild(&project);
    assert_eq!(fs::read(&withdrawn).unwrap(), b"retained output");
}

#[cfg(unix)]
#[test]
fn withdrawn_file_link_allows_rebuild_and_does_not_hide_later_conflicts() {
    for competing in [false, true] {
        let project = codex_rebuild_with_metadata_warning(|_| {});
        let link = project.out("codex/plugins/review");
        fs::remove_dir_all(&link).unwrap();
        let target = project.0.0.join("retained.txt");
        fs::write(&target, b"retained output").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(fs::metadata(&link).unwrap().is_file());

        if competing {
            assert!(link.file_name().unwrap() < std::ffi::OsStr::new("zzzz"));
            assert!(!project.0.0.join("plugins/zzzz").exists());
            project.write("out/codex/plugins/zzzz/plugin.json", COMPETING_REVIEW);
            let prior = inventory(&project.out("codex"));
            let sidecar = project.bytes(CODEX_SOURCEMAP);
            let outcome = project.run("build", &["--sourcemap"]);
            let diagnostics = log(&outcome);
            assert_eq!(outcome.status.code(), Some(1), "{diagnostics}");
            assert_eq!(
                codex_manifest_conflicts(&diagnostics),
                ["plugins/zzzz/plugin.json"]
            );
            assert!(
                !diagnostics.contains("out/codex/plugins/review"),
                "{diagnostics}"
            );
            assert_eq!(
                codex_helper_metadata_warnings(&diagnostics),
                1,
                "{diagnostics}"
            );
            assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");
            assert_eq!(inventory(&project.out("codex")), prior);
            assert_eq!(project.bytes(CODEX_SOURCEMAP), sidecar);
        } else {
            assert_successful_codex_rebuild(&project);
        }
        assert_eq!(fs::read_link(&link).unwrap(), target);
        assert_eq!(fs::read(&target).unwrap(), b"retained output");
    }
}

#[cfg(unix)]
#[test]
fn denied_codex_directory_reports_the_failed_operation() {
    use std::os::unix::fs::symlink;

    for (path, mode, operation) in [
        ("codex/plugins/helper", 0, "inspecting Codex directory"),
        ("codex/plugins", 0, "inspecting Codex directory"),
        ("codex/plugins", 0o111, "listing retained Codex packages in"),
        (
            "codex/plugins/helper",
            0o444,
            "checking Codex package manifest",
        ),
    ] {
        let project = codex_rebuild_with_metadata_warning(|_| {});
        let directory = project.out(path);
        let private = project.0.0.join("private");
        let saved = private.join("saved");
        let listing = mode == 0o111;
        if listing {
            project.write("out/codex/plugins/helper/plugin.json", COMPETING_REVIEW);
        }
        let saved_inventory = (mode == 0).then(|| {
            fs::create_dir(&private).unwrap();
            let before = inventory(&directory);
            fs::rename(&directory, &saved).unwrap();
            before
        });
        let prior = inventory(&project.out("codex"));
        let sidecar = project.bytes(CODEX_SOURCEMAP);
        let restricted = if mode == 0 {
            symlink(&saved, &directory).unwrap();
            &private
        } else {
            &directory
        };

        let outcome = rebuild_with_denied_path(&project, &directory, restricted, mode);
        let diagnostics = log(&outcome);
        assert_eq!(outcome.status.code(), Some(1), "{diagnostics}");
        assert_denied_operation(&diagnostics, path, mode, operation);
        assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");
        if let Some(before) = saved_inventory {
            assert_eq!(fs::read_link(&directory).unwrap(), saved);
            assert_eq!(inventory(&saved), before);
            fs::remove_file(&directory).unwrap();
        }
        assert_eq!(inventory(&project.out("codex")), prior);
        assert_eq!(project.bytes(CODEX_SOURCEMAP), sidecar);

        if mode == 0 && path == "codex/plugins/helper" {
            symlink(&saved, &directory).unwrap();
            assert!(fs::metadata(&directory).unwrap().is_dir());
            assert_successful_codex_rebuild(&project);
            assert_eq!(fs::read_link(&directory).unwrap(), saved);
        }
        if mode == 0o444 {
            assert_absent_manifest_rebuild(&project, &directory);
        }
    }
}

#[cfg(unix)]
fn rebuild_with_denied_path(
    project: &Collection,
    directory: &Path,
    restricted: &Path,
    mode: u32,
) -> Output {
    use std::io::ErrorKind;
    use std::os::unix::fs::PermissionsExt;

    struct RestorePermissions<'a>(&'a Path, fs::Permissions);
    impl Drop for RestorePermissions<'_> {
        fn drop(&mut self) {
            fs::set_permissions(self.0, self.1.clone()).unwrap();
        }
    }

    let restore = RestorePermissions(restricted, fs::metadata(restricted).unwrap().permissions());
    fs::set_permissions(restricted, fs::Permissions::from_mode(mode)).unwrap();
    assert!(fs::metadata(project.out("codex")).unwrap().is_dir());
    let error = match mode {
        0 => {
            assert!(fs::symlink_metadata(directory).unwrap().is_symlink());
            fs::metadata(directory).unwrap_err()
        },
        0o111 => {
            assert!(fs::metadata(directory).unwrap().is_dir());
            assert!(
                fs::symlink_metadata(project.out("codex/plugins/helper/plugin.json"))
                    .unwrap()
                    .is_file()
            );
            fs::read_dir(directory).unwrap_err()
        },
        _ => {
            assert!(fs::metadata(directory).unwrap().is_dir());
            fs::symlink_metadata(directory.join("plugin.json")).unwrap_err()
        },
    };
    assert_eq!(
        error.kind(),
        ErrorKind::PermissionDenied,
        "{}",
        directory.display()
    );

    let outcome = project.run("build", &["--sourcemap"]);
    drop(restore);
    outcome
}

#[cfg(unix)]
fn assert_denied_operation(diagnostics: &str, path: &str, mode: u32, operation: &str) {
    let diagnostic_path = if mode == 0o444 {
        format!("{path}/plugin.json")
    } else {
        path.into()
    };
    let context = format!("{operation} out/{diagnostic_path}");
    assert!(
        diagnostics.split("\n\n").any(|block| {
            block
                .lines()
                .any(|line| line.trim_end().ends_with(&context))
                && block.to_ascii_lowercase().contains("permission denied")
        }),
        "{diagnostics}"
    );
    if mode != 0o444 {
        assert!(
            !diagnostics.contains("checking Codex package manifest"),
            "{diagnostics}"
        );
    }
    if mode == 0 {
        assert!(
            !diagnostics.contains("listing retained Codex packages"),
            "{diagnostics}"
        );
        if path == "codex/plugins" {
            assert!(
                !diagnostics.contains("inspecting Codex directory out/codex/plugins/"),
                "{diagnostics}"
            );
        }
    }
    let expected = if mode == 0o111 {
        &["plugins/helper/plugin.json"][..]
    } else {
        &[]
    };
    assert_eq!(
        codex_manifest_conflicts(diagnostics),
        expected,
        "{diagnostics}"
    );
    assert_eq!(
        codex_helper_metadata_warnings(diagnostics),
        1,
        "{diagnostics}"
    );
}

#[cfg(unix)]
fn assert_absent_manifest_rebuild(project: &Collection, directory: &Path) {
    assert_eq!(
        fs::symlink_metadata(directory.join("plugin.json"))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    assert_successful_codex_rebuild(project);
}
