//! Manifest and marketplace index JSON, built from validated package metadata.

use super::manifest_rules::{
    Destination::{Entry, Index, Manifest},
    ManifestRules, SourceStyle, codex_asset_fields, codex_interface,
};
use super::model::PluginPackage;
use serde_json::{Map, Value};
use weaft_core::ir::{Author, CodexInterface, Marketplace, PluginManifest, package_root};
use weaft_hosts::capability::{HostCapabilities, PluginDisposition};
use weaft_hosts::kind::ArtifactKind;

fn string_fields<const N: usize>(
    fields: [(&'static str, Option<&String>); N],
) -> impl Iterator<Item = (&'static str, Value)> {
    fields
        .into_iter()
        .filter_map(|(name, text)| text.map(|text| (name, Value::String(text.clone()))))
}

pub(super) fn portable_metadata(m: &PluginManifest) -> impl Iterator<Item = (&'static str, Value)> {
    string_fields([
        ("category", m.category.as_ref()),
        ("display_name", m.display_name.as_ref()),
        ("documentation_url", m.documentation_url.as_ref()),
        ("privacy_policy_url", m.privacy_policy_url.as_ref()),
        ("support_url", m.support_url.as_ref()),
        ("terms_of_service_url", m.terms_of_service_url.as_ref()),
    ])
    .chain(
        (!m.dependencies.is_empty()).then(|| ("dependencies", serde_json::json!(m.dependencies))),
    )
}

fn codex_metadata(interface: &CodexInterface) -> impl Iterator<Item = (&'static str, Value)> {
    string_fields([
        (
            "targets.codex.interface.category",
            interface.category.as_ref(),
        ),
        (
            "targets.codex.interface.short_description",
            interface.short_description.as_ref(),
        ),
        (
            "targets.codex.interface.long_description",
            interface.long_description.as_ref(),
        ),
        (
            "targets.codex.interface.developer_name",
            interface.developer_name.as_ref(),
        ),
        (
            "targets.codex.interface.website_url",
            interface.website_url.as_ref(),
        ),
        (
            "targets.codex.interface.brand_color",
            interface.brand_color.as_ref(),
        ),
    ])
    .chain(
        [
            (
                "targets.codex.interface.capabilities",
                interface.capabilities.as_ref(),
            ),
            (
                "targets.codex.interface.default_prompt",
                interface.default_prompt.as_ref(),
            ),
        ]
        .into_iter()
        .filter_map(|(field, list)| list.map(|list| (field, serde_json::json!(list)))),
    )
    .chain(
        codex_asset_fields(interface)
            .map(|(field, path)| (field, Value::String(format!("./{path}")))),
    )
}

fn package_metadata(pkg: &PluginPackage<'_>) -> impl Iterator<Item = (&'static str, Value)> {
    let native = codex_interface(pkg.manifest)
        .into_iter()
        .flat_map(codex_metadata);
    let icon = pkg.icon_path.as_deref().map(|path| {
        let relative = path
            .strip_prefix(package_root(pkg.name))
            .expect("validated icon location");
        (
            "icon",
            Value::String(
                relative
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/"),
            ),
        )
    });
    let types = pkg
        .manifest
        .targets
        .as_ref()
        .and_then(|targets| targets.claude_code.as_ref())
        .and_then(|claude| claude.types.as_ref())
        .filter(|path| pkg.files.contains(&package_root(pkg.name).join(path)))
        .map(|path| {
            (
                "targets.claude-code.types",
                Value::String(format!("./{path}")),
            )
        });
    portable_metadata(pkg.manifest)
        .chain(native)
        .chain(icon)
        .chain(types)
}

pub(super) fn marketplace_metadata(
    market: &Marketplace,
) -> impl Iterator<Item = (&'static str, Value)> {
    string_fields([
        ("marketplace.description", market.description.as_ref()),
        ("marketplace.version", market.version.as_ref()),
    ])
}

/// Register only hook files that the package includes.
pub(super) fn native_hook_pointer(
    host: &HostCapabilities,
    pkg: &PluginPackage<'_>,
) -> Option<Value> {
    let declarations = pkg.manifest.native_hooks.get(host.id)?;
    let root = package_root(pkg.name);
    let paths = declarations
        .iter()
        .filter(|decl| pkg.files.contains(&root.join(&decl.path)));
    if host
        .hook_dialect
        .is_some_and(|dialect| dialect.native_source)
    {
        // Claude discovers the default automatically, before the explicitly registered paths.
        let files: Vec<_> = paths
            .filter(|decl| decl.path != "hooks/hooks.json")
            .map(|decl| Value::String(format!("./{}", decl.path)))
            .collect();
        (!files.is_empty()).then_some(Value::Array(files))
    } else {
        paths
            .map(|decl| Value::String(format!("./{}", decl.path)))
            .next()
    }
}

pub(super) fn entry_metadata(m: &PluginManifest) -> impl Iterator<Item = (&'static str, Value)> {
    m.marketplace_entry.iter().flat_map(|entry| {
        string_fields([
            ("marketplace_entry.description", entry.description.as_ref()),
            (
                "marketplace_entry.display_name",
                entry.display_name.as_ref(),
            ),
            ("marketplace_entry.category", entry.category.as_ref()),
            ("marketplace_entry.homepage", entry.homepage.as_ref()),
            ("marketplace_entry.repository", entry.repository.as_ref()),
            ("marketplace_entry.license", entry.license.as_ref()),
        ])
        .chain(
            [
                ("marketplace_entry.keywords", entry.keywords.as_ref()),
                ("marketplace_entry.tags", entry.tags.as_ref()),
            ]
            .into_iter()
            .filter_map(|(field, list)| list.map(|list| (field, serde_json::json!(list)))),
        )
        .chain(
            [
                ("marketplace_entry.strict", entry.strict),
                ("marketplace_entry.default_enabled", entry.default_enabled),
            ]
            .into_iter()
            .filter_map(|(field, value)| value.map(|value| (field, Value::Bool(value)))),
        )
        .chain(
            entry
                .author
                .as_ref()
                .map(|author| ("marketplace_entry.author", author_json(author, true))),
        )
    })
}

fn author_json(author: &Author, include_url: bool) -> Value {
    let mut entry = serde_json::json!({ "name": author.name });
    if let Some(email) = &author.email {
        entry["email"] = serde_json::json!(email);
    }
    if let Some(url) = author.url.as_ref().filter(|_| include_url) {
        entry["url"] = serde_json::json!(url);
    }
    entry
}

/// `./<layout>` when `pkg` ships the host's plugin hook file, so an all-dropped package has none.
pub(super) fn hook_pointer(host: &HostCapabilities, pkg: &PluginPackage<'_>) -> Option<String> {
    let layout = host
        .kinds
        .get(ArtifactKind::Hook)
        .plugin
        .layout
        .path_template;
    let path = package_root(pkg.name).join(layout);
    pkg.files.contains(&path).then(|| format!("./{layout}"))
}

pub(super) fn mcp_pointer(host: &HostCapabilities, pkg: &PluginPackage<'_>) -> Option<String> {
    let cell = host.kinds.get(ArtifactKind::McpServer).plugin;
    let path = cell.layout.path_template;
    (cell.disposition == PluginDisposition::NativeOptIn
        && pkg.files.contains(&package_root(pkg.name).join(path)))
    .then(|| format!("./{path}"))
}

pub(super) fn build_manifest_json(
    pkg: &PluginPackage<'_>,
    manifest_rules: &ManifestRules,
    hooks: Option<Value>,
    mcp: Option<String>,
) -> Value {
    let mut obj = Map::new();
    let m = pkg.manifest;
    if let Some(author) = &m.author {
        obj.insert(
            "author".into(),
            author_json(author, manifest_rules.author_url),
        );
    }
    for (key, value) in [
        ("description", &m.description),
        ("homepage", &m.homepage),
        ("license", &m.license),
        ("repository", &m.repository),
        ("version", &m.version),
    ] {
        if let Some(value) = value {
            obj.insert(key.into(), Value::String(value.clone()));
        }
    }
    if !m.keywords.is_empty() {
        obj.insert(
            "keywords".into(),
            Value::Array(
                m.keywords
                    .iter()
                    .map(|k| Value::String(k.clone()))
                    .collect(),
            ),
        );
    }
    let user_config =
        (!m.user_config.is_empty()).then(|| ("user_config", serde_json::json!(m.user_config)));
    manifest_rules.write_fields(&mut obj, Manifest, package_metadata(pkg).chain(user_config));
    if let Some(hooks) = hooks {
        obj.insert("hooks".into(), hooks);
    }
    if let Some(mcp) = mcp {
        obj.insert("mcpServers".into(), Value::String(mcp));
    }
    obj.insert("name".into(), Value::String(pkg.name.to_owned()));
    if let Some(schema) = manifest_rules.schema {
        obj.insert("$schema".into(), Value::String(schema.to_owned()));
    }
    if let Some(keys) = manifest_rules.keys {
        obj.retain(|key, _| keys.contains(&key.as_str()));
    }
    Value::Object(obj)
}

pub(super) fn build_index_json(
    packages: &[&PluginPackage<'_>],
    marketplace: &Marketplace,
    manifest_rules: &ManifestRules,
) -> Value {
    let mut owner = Map::new();
    if let Some(email) = &marketplace.owner.email {
        owner.insert("email".into(), Value::String(email.clone()));
    }
    owner.insert("name".into(), Value::String(marketplace.owner.name.clone()));

    let plugins: Vec<Value> = packages
        .iter()
        .map(|pkg| {
            let mut entry = Map::new();
            if let Some(description) = &pkg.manifest.description {
                entry.insert("description".into(), Value::String(description.clone()));
            }
            entry.insert("name".into(), Value::String(pkg.name.to_owned()));
            let rel = format!("./plugins/{}", pkg.name);
            let source = match manifest_rules.source {
                SourceStyle::RelativePath => Value::String(rel),
                SourceStyle::CodexLocal => {
                    let mut s = Map::new();
                    s.insert("path".into(), Value::String(rel));
                    s.insert("source".into(), Value::String("local".into()));
                    Value::Object(s)
                },
            };
            entry.insert("source".into(), source);
            if let Some(version) = &pkg.manifest.version {
                entry.insert("version".into(), Value::String(version.clone()));
            }
            manifest_rules.write_fields(
                &mut entry,
                Entry,
                package_metadata(pkg).chain(entry_metadata(pkg.manifest)),
            );
            Value::Object(entry)
        })
        .collect();

    let mut obj = Map::new();
    obj.insert("name".into(), Value::String(marketplace.name.clone()));
    obj.insert("owner".into(), Value::Object(owner));
    obj.insert("plugins".into(), Value::Array(plugins));
    manifest_rules.write_fields(&mut obj, Index, marketplace_metadata(marketplace));
    Value::Object(obj)
}
