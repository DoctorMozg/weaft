use super::*;
use crate::claude_code::ClaudeCode;
use crate::codex::Codex;
use crate::cursor::Cursor;
use crate::target::Target;
use serde_json::Value;
use std::path::PathBuf;
use weaft_core::plugin::{Author, Marketplace, Owner, PluginManifest};
use weaft_hosts::kind::ArtifactKind;

fn reviewer_kit_manifest() -> PluginManifest {
    PluginManifest {
        description: Some("Review helpers for pull requests.".to_owned()),
        version: Some("0.2.0".to_owned()),
        author: Some(Author {
            name: "weaft".to_owned(),
            email: Some("weaft@example.com".to_owned()),
            url: Some("https://example.com/weaft".to_owned()),
        }),
        homepage: Some("https://example.com/weaft/reviewer-kit".to_owned()),
        repository: Some("https://example.com/weaft/reviewer-kit.git".to_owned()),
        license: Some("MIT".to_owned()),
        ..PluginManifest::default()
    }
}

fn pkg<'a>(name: &'a str, manifest: &'a PluginManifest) -> PluginPackage<'a> {
    PluginPackage {
        name,
        manifest,
        icon_path: None,
        files: vec![PathBuf::from(format!("plugins/{name}/skills/s/SKILL.md"))],
        inline: Vec::new(),
    }
}

fn empty_pkg<'a>(name: &'a str, manifest: &'a PluginManifest) -> PluginPackage<'a> {
    PluginPackage {
        name,
        manifest,
        icon_path: None,
        files: Vec::new(),
        inline: Vec::new(),
    }
}

fn market(name: &str) -> Marketplace {
    Marketplace {
        name: name.to_owned(),
        description: None,
        version: None,
        owner: Owner {
            name: "weaft".to_owned(),
            email: None,
        },
    }
}

fn text(file: &EmittedFile) -> &str {
    std::str::from_utf8(&file.contents).expect("valid UTF-8")
}

#[test]
fn inline_only_package_is_nonempty() {
    let manifest = PluginManifest::default();
    let with_inline = PluginPackage {
        name: "greeter",
        manifest: &manifest,
        icon_path: None,
        files: Vec::new(),
        inline: vec![InlineArtifact {
            kind: ArtifactKind::Skill,
            name: "greet".to_owned(),
            description: "Say hello".to_owned(),
            body: "Hi\n".to_owned(),
            fields: Vec::new(),
        }],
    };
    assert!(!with_inline.is_empty());

    let empty = PluginPackage {
        name: "greeter",
        manifest: &manifest,
        icon_path: None,
        files: Vec::new(),
        inline: Vec::new(),
    };
    assert!(empty.is_empty());
}

#[test]
fn claude_manifest_full_golden() {
    let manifest = reviewer_kit_manifest();
    let files = ClaudeCode
        .package_files(
            ClaudeCode.capabilities(),
            &[pkg("reviewer-kit", &manifest)],
            None,
        )
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].relative_path,
        PathBuf::from("plugins/reviewer-kit/.claude-plugin/plugin.json")
    );
    assert_eq!(files[0].plugin.as_deref(), Some("reviewer-kit"));
    assert!(!files[0].concatenate);
    let expected = r#"{
  "author": {
    "email": "weaft@example.com",
    "name": "weaft",
    "url": "https://example.com/weaft"
  },
  "description": "Review helpers for pull requests.",
  "homepage": "https://example.com/weaft/reviewer-kit",
  "license": "MIT",
  "name": "reviewer-kit",
  "repository": "https://example.com/weaft/reviewer-kit.git",
  "version": "0.2.0"
}"#;
    assert_eq!(text(&files[0]), expected);
}

#[test]
fn claude_manifest_minimal() {
    let manifest = PluginManifest::default();
    let files = ClaudeCode
        .package_files(ClaudeCode.capabilities(), &[pkg("x", &manifest)], None)
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(text(&files[0]), "{\n  \"name\": \"x\"\n}");
}

#[test]
fn cursor_manifest_drops_author_url() {
    let manifest = reviewer_kit_manifest();
    let files = Cursor
        .package_files(
            Cursor.capabilities(),
            &[pkg("reviewer-kit", &manifest)],
            None,
        )
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].relative_path,
        PathBuf::from("plugins/reviewer-kit/.cursor-plugin/plugin.json")
    );
    let expected = r#"{
  "author": {
    "email": "weaft@example.com",
    "name": "weaft"
  },
  "description": "Review helpers for pull requests.",
  "homepage": "https://example.com/weaft/reviewer-kit",
  "license": "MIT",
  "name": "reviewer-kit",
  "repository": "https://example.com/weaft/reviewer-kit.git",
  "version": "0.2.0"
}"#;
    assert_eq!(text(&files[0]), expected);
}

#[test]
fn codex_requires_version_description_author() {
    let manifest = PluginManifest::default();
    let diags = Codex
        .package_files(Codex.capabilities(), &[pkg("alpha", &manifest)], None)
        .unwrap_err();
    assert_eq!(diags.len(), 3, "got: {diags:#?}");
    for field in ["version", "description", "author"] {
        assert!(
            diags.iter().any(|d| {
                d.is_error()
                    && d.rule() == &rules::WLP005
                    && d.plugin.as_deref() == Some("alpha")
                    && d.message.contains("alpha")
                    && d.message.contains("codex")
                    && d.message.contains(field)
            }),
            "missing WLP005 diagnostic for `{field}`; got: {diags:#?}"
        );
    }
}

#[test]
fn manifest_value_rules() {
    for bad_version in ["1.0", "01.0.0", "1.0.0-"] {
        let m = PluginManifest {
            version: Some(bad_version.to_owned()),
            ..PluginManifest::default()
        };
        let diags = ClaudeCode
            .package_files(ClaudeCode.capabilities(), &[pkg("a", &m)], None)
            .unwrap_err();
        assert_eq!(diags.len(), 1, "version `{bad_version}`: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP006);
        assert!(diags[0].message.contains("version"));
        assert!(diags[0].message.contains("claude-code"));
        assert!(diags[0].message.contains("`a`"));
    }

    let good_version = PluginManifest {
        version: Some("1.0.0-rc.1+b5".to_owned()),
        homepage: Some("https://x".to_owned()),
        repository: Some("git+ssh://example.com/repo.git".to_owned()),
        author: Some(Author {
            name: "t".to_owned(),
            email: None,
            url: Some("https://example.com/t".to_owned()),
        }),
        ..PluginManifest::default()
    };
    assert!(
        ClaudeCode
            .package_files(ClaudeCode.capabilities(), &[pkg("a", &good_version)], None)
            .is_ok()
    );

    let bad_homepage = PluginManifest {
        homepage: Some("example.com".to_owned()),
        ..PluginManifest::default()
    };
    let diags = ClaudeCode
        .package_files(ClaudeCode.capabilities(), &[pkg("a", &bad_homepage)], None)
        .unwrap_err();
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].rule(), &rules::WLP006);
    assert!(diags[0].message.contains("homepage"));

    let ok_manifest = PluginManifest::default();
    let bad_market = market("My Market");
    let diags = ClaudeCode
        .package_files(
            ClaudeCode.capabilities(),
            &[pkg("a", &ok_manifest)],
            Some(&bad_market),
        )
        .unwrap_err();
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].rule(), &rules::WLP006);
    assert_eq!(diags[0].plugin, None);
    assert!(diags[0].message.contains("marketplace.name"));
}

#[test]
fn index_sorted_skips_empty_and_styles_source() {
    let valid = PluginManifest {
        description: Some("Desc.".to_owned()),
        version: Some("1.0.0".to_owned()),
        author: Some(Author {
            name: "t".to_owned(),
            email: None,
            url: None,
        }),
        ..PluginManifest::default()
    };
    let packages = [pkg("b", &valid), pkg("a", &valid), empty_pkg("e", &valid)];
    let m = market("weaft-examples");

    let claude_files = ClaudeCode
        .package_files(ClaudeCode.capabilities(), &packages, Some(&m))
        .unwrap();
    let paths: Vec<&Path> = claude_files
        .iter()
        .map(|f| f.relative_path.as_path())
        .collect();
    assert_eq!(
        paths,
        vec![
            Path::new("plugins/a/.claude-plugin/plugin.json"),
            Path::new("plugins/b/.claude-plugin/plugin.json"),
            Path::new(".claude-plugin/marketplace.json"),
        ]
    );
    assert_eq!(claude_files[2].plugin, None);
    let claude_index: Value = serde_json::from_str(text(&claude_files[2])).unwrap();
    let names: Vec<&str> = claude_index["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["a", "b"]);
    assert_eq!(claude_index["plugins"][0]["source"], "./plugins/a");

    let codex_files = Codex
        .package_files(Codex.capabilities(), &packages, Some(&m))
        .unwrap();
    let codex_index: Value = serde_json::from_str(text(codex_files.last().unwrap())).unwrap();
    assert_eq!(
        codex_index["plugins"][0]["source"],
        serde_json::json!({ "path": "./plugins/a", "source": "local" })
    );
}

#[test]
fn no_marketplace_no_index_and_all_empty_no_files() {
    let m_data = PluginManifest::default();
    let files = ClaudeCode
        .package_files(ClaudeCode.capabilities(), &[pkg("a", &m_data)], None)
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].relative_path,
        PathBuf::from("plugins/a/.claude-plugin/plugin.json")
    );

    let m = market("weaft-examples");
    let files = ClaudeCode
        .package_files(
            ClaudeCode.capabilities(),
            &[empty_pkg("a", &m_data)],
            Some(&m),
        )
        .unwrap();
    assert!(files.is_empty());
}
