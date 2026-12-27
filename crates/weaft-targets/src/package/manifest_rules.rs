//! Per-host rules for generating and accounting for package metadata.

use super::model::PluginPackage;
use Destination::{Entry, Index, Manifest};
use FieldMapping as Field;
use serde_json::{Map, Value};
use weaft_core::ir::{CodexInterface, PluginManifest};

/// How a host's marketplace index encodes a plugin's `source` field.
#[derive(Clone, Copy)]
pub(super) enum SourceStyle {
    RelativePath,
    CodexLocal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Destination {
    Manifest,
    Entry,
    Index,
}

struct FieldMapping {
    source: &'static str,
    destination: Destination,
    key: &'static str,
    prefix: &'static str,
}

impl FieldMapping {
    const fn new(source: &'static str, destination: Destination, key: &'static str) -> Self {
        Self {
            source,
            destination,
            key,
            prefix: "",
        }
    }

    const fn icon(key: &'static str, prefix: &'static str) -> Self {
        Self {
            prefix,
            ..Self::new("icon", Manifest, key)
        }
    }

    fn write(&self, obj: &mut Map<String, Value>, value: Value) {
        let value = if self.prefix.is_empty() {
            value
        } else {
            Value::String(format!(
                "{}{}",
                self.prefix,
                value.as_str().expect("icon path")
            ))
        };
        if let Some((parent, key)) = self.key.split_once('.') {
            obj.entry(parent)
                .or_insert_with(|| Value::Object(Map::new()))[key] = value;
        } else {
            obj.insert(self.key.into(), value);
        }
    }
}

/// Per-host rules for generating and accounting for package metadata.
pub(super) struct ManifestRules {
    pub(super) required: &'static [&'static str],
    pub(super) schema: Option<&'static str>,
    pub(super) keys: Option<&'static [&'static str]>,
    pub(super) author_url: bool,
    pub(super) source: SourceStyle,
    pub(super) hooks: bool,
    inline_only: bool,
    fields: &'static [FieldMapping],
}

impl ManifestRules {
    const DEFAULT: Self = Self {
        required: &[],
        schema: None,
        keys: None,
        author_url: false,
        source: SourceStyle::RelativePath,
        hooks: false,
        inline_only: false,
        fields: &[],
    };

    pub(super) fn active_packages<'a, 'p>(
        &self,
        packages: &'a [PluginPackage<'p>],
    ) -> Vec<&'a PluginPackage<'p>> {
        let mut active: Vec<_> = packages
            .iter()
            .filter(|pkg| {
                if self.inline_only {
                    !pkg.inline.is_empty()
                } else {
                    !pkg.is_empty()
                }
            })
            .collect();
        active.sort_by_key(|pkg| pkg.name);
        active
    }

    pub(super) fn accepts(&self, field: &str) -> bool {
        self.fields.iter().any(|mapping| mapping.source == field)
    }

    pub(super) fn write_fields(
        &self,
        obj: &mut Map<String, Value>,
        destination: Destination,
        fields: impl IntoIterator<Item = (&'static str, Value)>,
    ) {
        for (field, value) in fields {
            if let Some(mapping) = self
                .fields
                .iter()
                .find(|mapping| mapping.destination == destination && mapping.source == field)
            {
                mapping.write(obj, value);
            }
        }
    }
}

const CLAUDE_CODE: ManifestRules = ManifestRules {
    author_url: true,
    fields: &[
        Field::new("user_config", Manifest, "userConfig"),
        Field::new("targets.claude-code.types", Manifest, "types"),
        Field::new("display_name", Manifest, "displayName"),
        Field::icon("icon", "./"),
        Field::new("documentation_url", Manifest, "documentationUrl"),
        Field::new("support_url", Manifest, "supportUrl"),
        Field::new("privacy_policy_url", Manifest, "privacyPolicyUrl"),
        Field::new("terms_of_service_url", Manifest, "termsOfServiceUrl"),
        Field::new("category", Entry, "category"),
        Field::new("marketplace_entry.description", Entry, "description"),
        Field::new("marketplace_entry.display_name", Entry, "displayName"),
        Field::new("marketplace_entry.category", Entry, "category"),
        Field::new("marketplace_entry.author", Entry, "author"),
        Field::new("marketplace_entry.homepage", Entry, "homepage"),
        Field::new("marketplace_entry.repository", Entry, "repository"),
        Field::new("marketplace_entry.license", Entry, "license"),
        Field::new("marketplace_entry.keywords", Entry, "keywords"),
        Field::new("marketplace_entry.tags", Entry, "tags"),
        Field::new("marketplace_entry.strict", Entry, "strict"),
        Field::new("marketplace_entry.default_enabled", Entry, "defaultEnabled"),
        Field::new("dependencies", Manifest, "dependencies"),
        Field::new("marketplace.description", Index, "metadata.description"),
        Field::new("marketplace.version", Index, "metadata.version"),
    ],
    ..ManifestRules::DEFAULT
};
const CODEX: ManifestRules = ManifestRules {
    required: &["version", "description", "author"],
    author_url: true,
    source: SourceStyle::CodexLocal,
    hooks: true,
    fields: &[
        Field::new("display_name", Manifest, "interface.displayName"),
        Field::new("privacy_policy_url", Manifest, "interface.privacyPolicyURL"),
        Field::new(
            "terms_of_service_url",
            Manifest,
            "interface.termsOfServiceURL",
        ),
        Field::new(
            "targets.codex.interface.category",
            Manifest,
            "interface.category",
        ),
        Field::new("targets.codex.interface.category", Entry, "category"),
        Field::new(
            "targets.codex.interface.short_description",
            Manifest,
            "interface.shortDescription",
        ),
        Field::new(
            "targets.codex.interface.long_description",
            Manifest,
            "interface.longDescription",
        ),
        Field::new(
            "targets.codex.interface.developer_name",
            Manifest,
            "interface.developerName",
        ),
        Field::new(
            "targets.codex.interface.capabilities",
            Manifest,
            "interface.capabilities",
        ),
        Field::new(
            "targets.codex.interface.default_prompt",
            Manifest,
            "interface.defaultPrompt",
        ),
        Field::new(
            "targets.codex.interface.website_url",
            Manifest,
            "interface.websiteURL",
        ),
        Field::new(
            "targets.codex.interface.brand_color",
            Manifest,
            "interface.brandColor",
        ),
        Field::new("targets.codex.interface.logo", Manifest, "interface.logo"),
        Field::new(
            "targets.codex.interface.composer_icon",
            Manifest,
            "interface.composerIcon",
        ),
    ],
    ..ManifestRules::DEFAULT
};
const OPENCODE: ManifestRules = ManifestRules {
    inline_only: true,
    ..ManifestRules::DEFAULT
};
const ANTIGRAVITY: ManifestRules = ManifestRules {
    required: &["version"],
    schema: Some("https://antigravity.google/schemas/v1/plugin.json"),
    keys: Some(&[
        "$schema",
        "name",
        "displayName",
        "display_name",
        "description",
        "version",
        "disabled",
        "logo",
        "suggestedPrompts",
        "suggested_prompts",
        "skills",
        "author",
        "homepage",
        "repository",
        "license",
        "keywords",
        "extensions",
        "source",
        "sourcePath",
        "source_path",
    ]),
    author_url: true,
    fields: &[
        Field::new("display_name", Manifest, "displayName"),
        Field::icon("logo", ""),
    ],
    ..ManifestRules::DEFAULT
};

pub(super) fn manifest_rules(host: &str) -> Option<&'static ManifestRules> {
    Some(match host {
        "claude-code" => &CLAUDE_CODE,
        "codex" => &CODEX,
        "cursor" => &ManifestRules::DEFAULT,
        "opencode" => &OPENCODE,
        "antigravity" => &ANTIGRAVITY,
        _ => return None,
    })
}

pub(crate) fn opencode_packages<'a, 'p>(
    packages: &'a [PluginPackage<'p>],
) -> Vec<&'a PluginPackage<'p>> {
    OPENCODE.active_packages(packages)
}

pub(super) fn codex_interface(m: &PluginManifest) -> Option<&CodexInterface> {
    m.targets.as_ref()?.codex.as_ref()?.interface.as_ref()
}

pub(super) fn codex_asset_fields(
    interface: &CodexInterface,
) -> impl Iterator<Item = (&'static str, &str)> {
    [
        ("targets.codex.interface.logo", interface.logo.as_deref()),
        (
            "targets.codex.interface.composer_icon",
            interface.composer_icon.as_deref(),
        ),
    ]
    .into_iter()
    .filter_map(|(field, path)| path.map(|path| (field, path.strip_prefix("./").unwrap_or(path))))
}
