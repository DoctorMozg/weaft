//! Plugin package manifests, marketplace indexes and metadata validation (ADR-0013).

use crate::EmittedFile;
use std::path::PathBuf;
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::map::MappedFields;
use weaft_core::plugin::{Marketplace, PluginManifest, is_kebab_name, package_root};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

/// An artifact whose plugin-scope placement is `Inline` (embedded in a generated code plugin
/// rather than written as a standalone file).
#[derive(Debug, Clone)]
pub struct InlineArtifact {
    pub kind: ArtifactKind,
    pub name: String,
    pub description: String,
    pub body: String,
    pub fields: MappedFields,
}

/// One plugin's compiled package contents for a single host.
#[derive(Debug)]
pub struct PluginPackage<'a> {
    pub name: &'a str,
    pub manifest: &'a PluginManifest,
    /// Relative paths of this plugin's `Package`-placement files on this host.
    pub files: Vec<PathBuf>,
    /// This plugin's `Inline`-placement artifacts on this host.
    pub inline: Vec<InlineArtifact>,
}

impl PluginPackage<'_> {
    /// True when the plugin has neither package-scoped files nor inline artifacts on this host.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.inline.is_empty()
    }
}

/// How a host's marketplace index encodes a plugin's `source` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceStyle {
    /// `"./plugins/<plugin>"` (Claude Code, Cursor).
    RelativePath,
    /// `{"path": "./plugins/<plugin>", "source": "local"}` (Codex).
    CodexLocal,
}

/// Per-host rules for generating plugin manifests and marketplace indexes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ManifestRules {
    pub required: &'static [&'static str],
    pub author_url: bool,
    pub dependencies: bool,
    pub source: SourceStyle,
}

/// Validate package metadata and emit manifests + optional marketplace index for one host.
pub(crate) fn manifest_and_index(
    host: &HostCapabilities,
    manifest_rules: &ManifestRules,
    packages: &[PluginPackage<'_>],
    marketplace: Option<&Marketplace>,
) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
    package_metadata(host, manifest_rules, packages, marketplace, false)
}

/// Like [`manifest_and_index`], but a manifest whose package ships the host's plugin hook file
/// points at it under `hooks` (Codex reads plugin hooks only through this key, ADR-0027 D6).
pub(crate) fn manifest_and_index_with_hooks(
    host: &HostCapabilities,
    manifest_rules: &ManifestRules,
    packages: &[PluginPackage<'_>],
    marketplace: Option<&Marketplace>,
) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
    package_metadata(host, manifest_rules, packages, marketplace, true)
}

fn package_metadata(
    host: &HostCapabilities,
    manifest_rules: &ManifestRules,
    packages: &[PluginPackage<'_>],
    marketplace: Option<&Marketplace>,
    hook_pointers: bool,
) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
    let Some(spec) = host.package else {
        return Ok(Vec::new());
    };

    let mut non_empty: Vec<&PluginPackage<'_>> =
        packages.iter().filter(|pkg| !pkg.is_empty()).collect();
    if non_empty.is_empty() {
        return Ok(Vec::new());
    }
    non_empty.sort_by_key(|pkg| pkg.name);

    let mut errors = Vec::new();
    for pkg in &non_empty {
        validate_package(pkg, host.id, manifest_rules, &mut errors);
    }
    if spec.index_path.is_some() {
        if let Some(market) = marketplace {
            if !is_kebab_name(&market.name) {
                errors.push(
                    Diagnostic::error(
                        &rules::WLP006,
                        format!(
                            "invalid `marketplace.name` `{}` for `{}` index: must be kebab-case",
                            market.name, host.id
                        ),
                    )
                    .with_host(host.id),
                );
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let mut files = Vec::new();
    if let Some(manifest_path) = spec.manifest_path {
        for pkg in &non_empty {
            let hooks = hook_pointers.then(|| hook_pointer(host, pkg)).flatten();
            let value = build_manifest_json(pkg, manifest_rules, hooks);
            let json = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned());
            let mut file = EmittedFile::text(package_root(pkg.name).join(manifest_path), json);
            file.plugin = Some(pkg.name.to_owned());
            files.push(file);
        }
    }
    if let (Some(index_path), Some(market)) = (spec.index_path, marketplace) {
        let value = build_index_json(&non_empty, market, manifest_rules.source);
        let json = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned());
        files.push(EmittedFile::text(index_path, json));
    }
    Ok(files)
}

fn validate_package(
    pkg: &PluginPackage<'_>,
    host_id: &str,
    manifest_rules: &ManifestRules,
    errors: &mut Vec<Diagnostic>,
) {
    validate_required_fields(pkg, host_id, manifest_rules.required, errors);
    validate_manifest_values(pkg, host_id, errors);
}

fn validate_required_fields(
    pkg: &PluginPackage<'_>,
    host_id: &str,
    required: &[&str],
    errors: &mut Vec<Diagnostic>,
) {
    let m = pkg.manifest;
    for &field in required {
        let missing = match field {
            "version" => m.version.is_none(),
            "description" => m.description.as_deref().is_none_or(|s| s.trim().is_empty()),
            "author" => m.author.as_ref().is_none_or(|a| a.name.trim().is_empty()),
            _ => false,
        };
        if missing {
            errors.push(
                Diagnostic::error(
                    &rules::WLP005,
                    format!(
                        "plugin `{}` is missing required `{field}` field for `{host_id}` manifest",
                        pkg.name
                    ),
                )
                .with_plugin(Some(pkg.name))
                .with_host(host_id),
            );
        }
    }
}

pub(crate) fn validate_manifest_values(
    pkg: &PluginPackage<'_>,
    host_id: &str,
    errors: &mut Vec<Diagnostic>,
) {
    let m = pkg.manifest;
    if let Some(version) = &m.version {
        if !is_valid_semver(version) {
            errors.push(
                Diagnostic::error(
                    &rules::WLP006,
                    format!(
                        "plugin `{}` has invalid `version` `{version}` for `{host_id}` manifest: \
                         must be semver (MAJOR.MINOR.PATCH)",
                        pkg.name
                    ),
                )
                .with_plugin(Some(pkg.name))
                .with_host(host_id),
            );
        }
    }
    for (field, value) in [
        ("homepage", m.homepage.as_deref()),
        ("repository", m.repository.as_deref()),
        (
            "author.url",
            m.author.as_ref().and_then(|a| a.url.as_deref()),
        ),
    ] {
        if let Some(url) = value {
            if !is_valid_url(url) {
                errors.push(
                    Diagnostic::error(
                        &rules::WLP006,
                        format!(
                            "plugin `{}` has invalid `{field}` `{url}` for `{host_id}` manifest: \
                             must start with a URI scheme",
                            pkg.name
                        ),
                    )
                    .with_plugin(Some(pkg.name))
                    .with_host(host_id),
                );
            }
        }
    }
}

/// SemVer 2.0.0: `MAJOR.MINOR.PATCH`, no leading zeros on numeric parts, optional `-pre`/`+build`.
fn is_valid_semver(value: &str) -> bool {
    let (without_build, build) = match value.split_once('+') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    if let Some(build) = build {
        if !is_valid_dot_idents(build, false) {
            return false;
        }
    }

    let (core, pre) = match without_build.split_once('-') {
        Some((head, tail)) => (head, Some(tail)),
        None => (without_build, None),
    };
    if let Some(pre) = pre {
        if !is_valid_dot_idents(pre, true) {
            return false;
        }
    }

    let mut parts = core.split('.');
    let valid_core = parts
        .by_ref()
        .take(3)
        .filter(|part| is_valid_numeric_ident(part))
        .count()
        == 3;
    valid_core && parts.next().is_none()
}

fn is_valid_numeric_ident(part: &str) -> bool {
    !part.is_empty()
        && part.bytes().all(|b| b.is_ascii_digit())
        && (part.len() == 1 || !part.starts_with('0'))
}

fn is_valid_dot_idents(text: &str, reject_numeric_leading_zero: bool) -> bool {
    if text.is_empty() {
        return false;
    }
    text.split('.').all(|ident| {
        if ident.is_empty()
            || !ident
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
        if reject_numeric_leading_zero && ident.bytes().all(|b| b.is_ascii_digit()) {
            return ident.len() == 1 || !ident.starts_with('0');
        }
        true
    })
}

/// URI scheme (`[A-Za-z][A-Za-z0-9+.-]*:`) followed by a non-empty rest.
fn is_valid_url(value: &str) -> bool {
    let Some((scheme, rest)) = value.split_once(':') else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    let mut bytes = scheme.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
}

/// `./<layout>` when `pkg` ships the host's plugin hook file, so an all-dropped package has none.
fn hook_pointer(host: &HostCapabilities, pkg: &PluginPackage<'_>) -> Option<String> {
    let layout = host
        .kinds
        .get(ArtifactKind::Hook)
        .plugin
        .layout
        .path_template;
    let path = package_root(pkg.name).join(layout);
    pkg.files.contains(&path).then(|| format!("./{layout}"))
}

fn build_manifest_json(
    pkg: &PluginPackage<'_>,
    manifest_rules: &ManifestRules,
    hooks: Option<String>,
) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    let m = pkg.manifest;
    if let Some(author) = &m.author {
        let mut entry = serde_json::json!({ "name": author.name });
        if let Some(email) = &author.email {
            entry["email"] = serde_json::json!(email);
        }
        if let Some(url) = author.url.as_ref().filter(|_| manifest_rules.author_url) {
            entry["url"] = serde_json::json!(url);
        }
        obj.insert("author".into(), entry);
    }
    if manifest_rules.dependencies && !m.dependencies.is_empty() {
        obj.insert("dependencies".into(), serde_json::json!(m.dependencies));
    }
    for (key, value) in [
        ("description", &m.description),
        ("homepage", &m.homepage),
        ("license", &m.license),
        ("repository", &m.repository),
        ("version", &m.version),
    ] {
        if let Some(value) = value {
            obj.insert(key.into(), serde_json::Value::String(value.clone()));
        }
    }
    if !m.keywords.is_empty() {
        obj.insert(
            "keywords".into(),
            serde_json::Value::Array(
                m.keywords
                    .iter()
                    .map(|k| serde_json::Value::String(k.clone()))
                    .collect(),
            ),
        );
    }
    if let Some(hooks) = hooks {
        obj.insert("hooks".into(), serde_json::Value::String(hooks));
    }
    obj.insert(
        "name".into(),
        serde_json::Value::String(pkg.name.to_owned()),
    );
    serde_json::Value::Object(obj)
}

fn build_index_json(
    packages: &[&PluginPackage<'_>],
    marketplace: &Marketplace,
    source_style: SourceStyle,
) -> serde_json::Value {
    let mut owner = serde_json::Map::new();
    if let Some(email) = &marketplace.owner.email {
        owner.insert("email".into(), serde_json::Value::String(email.clone()));
    }
    owner.insert(
        "name".into(),
        serde_json::Value::String(marketplace.owner.name.clone()),
    );

    let plugins: Vec<serde_json::Value> = packages
        .iter()
        .map(|pkg| {
            let mut entry = serde_json::Map::new();
            if let Some(description) = &pkg.manifest.description {
                entry.insert(
                    "description".into(),
                    serde_json::Value::String(description.clone()),
                );
            }
            entry.insert(
                "name".into(),
                serde_json::Value::String(pkg.name.to_owned()),
            );
            let rel = format!("./plugins/{}", pkg.name);
            let source = match source_style {
                SourceStyle::RelativePath => serde_json::Value::String(rel),
                SourceStyle::CodexLocal => {
                    let mut s = serde_json::Map::new();
                    s.insert("path".into(), serde_json::Value::String(rel));
                    s.insert("source".into(), serde_json::Value::String("local".into()));
                    serde_json::Value::Object(s)
                },
            };
            entry.insert("source".into(), source);
            if let Some(version) = &pkg.manifest.version {
                entry.insert("version".into(), serde_json::Value::String(version.clone()));
            }
            serde_json::Value::Object(entry)
        })
        .collect();

    let mut obj = serde_json::Map::new();
    obj.insert(
        "name".into(),
        serde_json::Value::String(marketplace.name.clone()),
    );
    obj.insert("owner".into(), serde_json::Value::Object(owner));
    obj.insert("plugins".into(), serde_json::Value::Array(plugins));
    serde_json::Value::Object(obj)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Target;
    use crate::claude_code::ClaudeCode;
    use crate::codex::Codex;
    use crate::cursor::Cursor;
    use weaft_core::plugin::{Author, Owner};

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
            files: vec![PathBuf::from(format!("plugins/{name}/skills/s/SKILL.md"))],
            inline: Vec::new(),
        }
    }

    fn empty_pkg<'a>(name: &'a str, manifest: &'a PluginManifest) -> PluginPackage<'a> {
        PluginPackage {
            name,
            manifest,
            files: Vec::new(),
            inline: Vec::new(),
        }
    }

    fn market(name: &str) -> Marketplace {
        Marketplace {
            name: name.to_owned(),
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
            files: Vec::new(),
            inline: Vec::new(),
        };
        assert!(empty.is_empty());
    }

    #[test]
    fn claude_manifest_full_golden() {
        let manifest = reviewer_kit_manifest();
        let files = ClaudeCode
            .package_files(&[pkg("reviewer-kit", &manifest)], None)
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
            .package_files(&[pkg("x", &manifest)], None)
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(text(&files[0]), "{\n  \"name\": \"x\"\n}");
    }

    #[test]
    fn cursor_manifest_drops_author_url() {
        let manifest = reviewer_kit_manifest();
        let files = Cursor
            .package_files(&[pkg("reviewer-kit", &manifest)], None)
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
            .package_files(&[pkg("alpha", &manifest)], None)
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
            let diags = ClaudeCode.package_files(&[pkg("a", &m)], None).unwrap_err();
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
                .package_files(&[pkg("a", &good_version)], None)
                .is_ok()
        );

        let bad_homepage = PluginManifest {
            homepage: Some("example.com".to_owned()),
            ..PluginManifest::default()
        };
        let diags = ClaudeCode
            .package_files(&[pkg("a", &bad_homepage)], None)
            .unwrap_err();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].rule(), &rules::WLP006);
        assert!(diags[0].message.contains("homepage"));

        let ok_manifest = PluginManifest::default();
        let bad_market = market("My Market");
        let diags = ClaudeCode
            .package_files(&[pkg("a", &ok_manifest)], Some(&bad_market))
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

        let claude_files = ClaudeCode.package_files(&packages, Some(&m)).unwrap();
        let paths: Vec<&std::path::Path> = claude_files
            .iter()
            .map(|f| f.relative_path.as_path())
            .collect();
        assert_eq!(
            paths,
            vec![
                std::path::Path::new("plugins/a/.claude-plugin/plugin.json"),
                std::path::Path::new("plugins/b/.claude-plugin/plugin.json"),
                std::path::Path::new(".claude-plugin/marketplace.json"),
            ]
        );
        assert_eq!(claude_files[2].plugin, None);
        let claude_index: serde_json::Value = serde_json::from_str(text(&claude_files[2])).unwrap();
        let names: Vec<&str> = claude_index["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["a", "b"]);
        assert_eq!(claude_index["plugins"][0]["source"], "./plugins/a");

        let codex_files = Codex.package_files(&packages, Some(&m)).unwrap();
        let codex_index: serde_json::Value =
            serde_json::from_str(text(codex_files.last().unwrap())).unwrap();
        assert_eq!(
            codex_index["plugins"][0]["source"],
            serde_json::json!({ "path": "./plugins/a", "source": "local" })
        );
    }

    #[test]
    fn no_marketplace_no_index_and_all_empty_no_files() {
        let m_data = PluginManifest::default();
        let files = ClaudeCode
            .package_files(&[pkg("a", &m_data)], None)
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(
            files[0].relative_path,
            PathBuf::from("plugins/a/.claude-plugin/plugin.json")
        );

        let m = market("weaft-examples");
        let files = ClaudeCode
            .package_files(&[empty_pkg("a", &m_data)], Some(&m))
            .unwrap();
        assert!(files.is_empty());
    }
}
