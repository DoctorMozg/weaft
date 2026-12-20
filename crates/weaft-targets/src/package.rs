//! Plugin package manifests, marketplace indexes and metadata validation (ADR-0013).

use crate::EmittedFile;
use Destination::{Entry, Index, Manifest};
use FieldMapping as Field;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::map::MappedFields;
use weaft_core::plugin::{
    CodexInterface, Marketplace, PluginManifest, is_kebab_name, package_root,
};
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
    /// Host-relative destination of the selected icon, also present in `files`.
    pub icon_path: Option<PathBuf>,
    /// This plugin's `Inline`-placement artifacts on this host.
    pub inline: Vec<InlineArtifact>,
}

impl PluginPackage<'_> {
    /// True when the plugin has neither package-scoped files nor inline artifacts on this host.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inline.is_empty()
            && self
                .files
                .iter()
                .all(|path| Some(path) == self.icon_path.as_ref())
    }
}

/// How a host's marketplace index encodes a plugin's `source` field.
#[derive(Clone, Copy)]
enum SourceStyle {
    RelativePath,
    CodexLocal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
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
struct ManifestRules {
    required: &'static [&'static str],
    schema: Option<&'static str>,
    keys: Option<&'static [&'static str]>,
    author_url: bool,
    source: SourceStyle,
    hooks: bool,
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

    fn active_packages<'a, 'p>(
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

    fn accepts(&self, field: &str) -> bool {
        self.fields.iter().any(|mapping| mapping.source == field)
    }

    fn write_fields(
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
        Field::new("display_name", Manifest, "displayName"),
        Field::icon("icon", "./"),
        Field::new("documentation_url", Manifest, "documentationUrl"),
        Field::new("support_url", Manifest, "supportUrl"),
        Field::new("privacy_policy_url", Manifest, "privacyPolicyUrl"),
        Field::new("terms_of_service_url", Manifest, "termsOfServiceUrl"),
        Field::new("category", Entry, "category"),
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

fn manifest_rules(host: &str) -> Option<&'static ManifestRules> {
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

/// Collect one grouped warning per unsupported field for a successful package stage.
/// `files` are the manifest, inline and index outputs returned by [`crate::Target::package_files`].
#[must_use]
pub fn manifest_metadata_advisories(
    host: &HostCapabilities,
    packages: &[PluginPackage<'_>],
    marketplace: Option<&Marketplace>,
    files: &[EmittedFile],
) -> Vec<Diagnostic> {
    let (Some(spec), Some(manifest_rules)) = (host.package, manifest_rules(host.id)) else {
        return Vec::new();
    };
    let mut skipped = BTreeMap::<_, BTreeSet<_>>::new();
    for pkg in manifest_rules.active_packages(packages) {
        for (field, _) in portable_metadata(pkg.manifest) {
            if !manifest_rules.accepts(field) {
                skipped.entry(field).or_default().insert(pkg.name);
            }
        }
    }
    if let (Some(market), Some(index)) = (marketplace, spec.index_path) {
        if files
            .iter()
            .any(|file| file.relative_path == Path::new(index))
        {
            for (field, _) in marketplace_metadata(market) {
                if !manifest_rules.accepts(field) {
                    skipped.entry(field).or_default();
                }
            }
        }
    }
    skipped
        .into_iter()
        .map(|(field, plugins)| {
            let affected = plugins
                .into_iter()
                .map(|name| format!("`{name}`"))
                .collect::<Vec<_>>();
            let scope = if affected.is_empty() {
                " in the marketplace index".to_owned()
            } else {
                format!(" for plugins {}", affected.join(", "))
            };
            let mut diagnostic = Diagnostic::warning(
                &rules::WLP023,
                format!("`{}` skips manifest metadata `{field}`{scope}", host.id),
            )
            .with_host(host.id);
            if host.id == "codex" && field == "category" {
                diagnostic = diagnostic.with_help(
                    "Set `targets.codex.interface.category` for Codex's listing category.",
                );
            }
            diagnostic
        })
        .collect()
}

/// Validate package metadata and emit manifests and an optional marketplace index for one host.
pub(crate) fn manifest_and_index(
    host: &HostCapabilities,
    packages: &[PluginPackage<'_>],
    marketplace: Option<&Marketplace>,
) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
    let Some(spec) = host.package else {
        return Ok(Vec::new());
    };

    let manifest_rules = manifest_rules(host.id).expect("manifest rules for package host");
    let non_empty = manifest_rules.active_packages(packages);
    if non_empty.is_empty() {
        return Ok(Vec::new());
    }

    let mut errors = Vec::new();
    for pkg in &non_empty {
        validate_package(pkg, host.id, manifest_rules, &mut errors);
    }
    if spec.index_path.is_some() {
        if let Some(market) = marketplace {
            if let Some(version) = market.version.as_deref().filter(|v| !is_valid_semver(v)) {
                errors.push(Diagnostic::error(
                    &rules::WLP006,
                    format!("invalid `marketplace.version` `{version}` for `{}` index: must be semver (MAJOR.MINOR.PATCH)", host.id),
                ).with_host(host.id));
            }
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
            let hooks = manifest_rules
                .hooks
                .then(|| hook_pointer(host, pkg))
                .flatten();
            let value = build_manifest_json(pkg, manifest_rules, hooks);
            let json = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned());
            let mut file = EmittedFile::text(package_root(pkg.name).join(manifest_path), json);
            file.plugin = Some(pkg.name.to_owned());
            files.push(file);
        }
    }
    if let (Some(index_path), Some(market)) = (spec.index_path, marketplace) {
        let value = build_index_json(&non_empty, market, manifest_rules);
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
    validate_icon_path(pkg, host_id, errors);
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

    validate_portable_listing(pkg, host_id, errors);
    if host_id == "codex" {
        if let Some(interface) = codex_interface(m) {
            validate_codex_interface(pkg, host_id, interface, errors);
        }
    }
}

fn validate_portable_listing(pkg: &PluginPackage<'_>, host_id: &str, errors: &mut Vec<Diagnostic>) {
    let m = pkg.manifest;
    for (field, value) in [
        ("display_name", m.display_name.as_deref()),
        ("category", m.category.as_deref()),
    ] {
        if value.is_some_and(|text| text.trim().is_empty()) {
            errors.push(invalid_metadata(pkg, host_id, field, "must be non-empty"));
        }
    }
    for (field, value) in [
        ("documentation_url", m.documentation_url.as_deref()),
        ("support_url", m.support_url.as_deref()),
        ("privacy_policy_url", m.privacy_policy_url.as_deref()),
        ("terms_of_service_url", m.terms_of_service_url.as_deref()),
    ] {
        if let Some(url) = value.filter(|url| !is_valid_https_url(url)) {
            errors.push(invalid_metadata(
                pkg,
                host_id,
                field,
                &format!("`{url}` must be an https:// URL"),
            ));
        }
    }
}

fn validate_codex_interface(
    pkg: &PluginPackage<'_>,
    host_id: &str,
    interface: &CodexInterface,
    errors: &mut Vec<Diagnostic>,
) {
    const WEBSITE_URL: &str = "targets.codex.interface.website_url";
    if let Some(url) = interface
        .website_url
        .as_deref()
        .filter(|url| !is_valid_https_url(url))
    {
        errors.push(invalid_metadata(
            pkg,
            host_id,
            WEBSITE_URL,
            &format!("`{url}` must be an https:// URL"),
        ));
    }
    if let Some(color) = interface.brand_color.as_deref().filter(|color| {
        !color
            .strip_prefix('#')
            .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
    }) {
        errors.push(invalid_metadata(
            pkg,
            host_id,
            "targets.codex.interface.brand_color",
            &format!("`{color}` must be a #RRGGBB hex color"),
        ));
    }
    if let Some(prompts) = &interface.default_prompt {
        validate_default_prompts(pkg, host_id, prompts, errors);
    }
}

fn validate_icon_path(pkg: &PluginPackage<'_>, host_id: &str, errors: &mut Vec<Diagnostic>) {
    if let Some(path) = &pkg.icon_path {
        let in_package = path
            .strip_prefix(package_root(pkg.name))
            .is_ok_and(|relative| {
                !relative.as_os_str().is_empty()
                    && relative
                        .components()
                        .all(|part| matches!(part, std::path::Component::Normal(_)))
            });
        if !in_package || !pkg.files.contains(path) {
            errors.push(invalid_metadata(
                pkg,
                host_id,
                "icon",
                &format!("`{}` is missing from the package inventory", path.display()),
            ));
        }
    }
}

fn invalid_metadata(pkg: &PluginPackage<'_>, host: &str, field: &str, reason: &str) -> Diagnostic {
    Diagnostic::error(
        &rules::WLP006,
        format!(
            "plugin `{}` has invalid `{field}` for `{host}` manifest: {reason}",
            pkg.name
        ),
    )
    .with_plugin(Some(pkg.name))
    .with_host(host)
}

fn validate_default_prompts(
    pkg: &PluginPackage<'_>,
    host: &str,
    prompts: &[String],
    errors: &mut Vec<Diagnostic>,
) {
    const FIELD: &str = "targets.codex.interface.default_prompt";
    if prompts.len() > 3 {
        let reason = format!("got {} prompts, at most 3 are allowed", prompts.len());
        errors.push(invalid_metadata(pkg, host, FIELD, &reason));
    }
    for (index, prompt) in prompts.iter().enumerate() {
        let length = prompt
            .split_whitespace()
            .map(|word| word.chars().count() + 1)
            .sum::<usize>()
            .saturating_sub(1);
        if !(1..=512).contains(&length) {
            let reason = format!(
                "entry {} has {length} Unicode scalars after whitespace collapse, expected 1–512",
                index + 1
            );
            errors.push(invalid_metadata(pkg, host, FIELD, &reason));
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

fn is_valid_https_url(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    if rest
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\')
    {
        return false;
    }
    let (authority, _) = rest.split_once(['/', '?', '#']).unwrap_or((rest, ""));
    let host_port = match authority.split_once('@') {
        Some((userinfo, host)) if valid_authority_component(userinfo, true) => host,
        Some(_) => return false,
        None => authority,
    };
    if let Some(ipv6) = host_port.strip_prefix('[') {
        return ipv6.split_once(']').is_some_and(|(address, port)| {
            address.parse::<std::net::Ipv6Addr>().is_ok()
                && (port.is_empty() || port.strip_prefix(':').is_some_and(valid_port))
        });
    }
    let (host, port) = host_port
        .split_once(':')
        .map_or((host_port, None), |(host, port)| (host, Some(port)));
    !host.is_empty() && valid_authority_component(host, false) && port.is_none_or(valid_port)
}

fn registered_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || !byte.is_ascii() || b"-._~!$&'()*+,;=".contains(&byte)
}

fn valid_authority_component(value: &str, userinfo: bool) -> bool {
    let mut bytes = value.bytes();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        match byte {
            b'%' => {
                let Some(high) = bytes.next().and_then(|byte| char::from(byte).to_digit(16)) else {
                    return false;
                };
                let Some(low) = bytes.next().and_then(|byte| char::from(byte).to_digit(16)) else {
                    return false;
                };
                let Ok(byte) = u8::try_from(high * 16 + low) else {
                    return false;
                };
                decoded.push(byte);
            },
            b':' if userinfo => {},
            byte if registered_name_byte(byte) => decoded.push(byte),
            _ => return false,
        }
    }
    // HTTPS consumers decode registered names before interpreting the host.
    userinfo
        || (decoded.iter().copied().all(registered_name_byte)
            && std::str::from_utf8(&decoded).is_ok_and(|host| {
                if host.contains('.')
                    && host
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || byte == b'.')
                {
                    return host.parse::<std::net::Ipv4Addr>().is_ok();
                }
                !host.chars().any(|ch| ch.is_whitespace() || ch.is_control())
            }))
}

fn valid_port(port: &str) -> bool {
    port.is_empty()
        || (port.bytes().all(|byte| byte.is_ascii_digit()) && port.parse::<u16>().is_ok())
}

fn string_fields<const N: usize>(
    fields: [(&'static str, Option<&String>); N],
) -> impl Iterator<Item = (&'static str, Value)> {
    fields
        .into_iter()
        .filter_map(|(name, text)| text.map(|text| (name, Value::String(text.clone()))))
}

fn portable_metadata(m: &PluginManifest) -> impl Iterator<Item = (&'static str, Value)> {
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

fn codex_interface(m: &PluginManifest) -> Option<&CodexInterface> {
    m.targets.as_ref()?.codex.as_ref()?.interface.as_ref()
}

fn package_metadata(pkg: &PluginPackage<'_>) -> impl Iterator<Item = (&'static str, Value)> {
    let native = codex_interface(pkg.manifest)
        .into_iter()
        .flat_map(|interface| {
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
        });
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
    portable_metadata(pkg.manifest).chain(native).chain(icon)
}

fn marketplace_metadata(market: &Marketplace) -> impl Iterator<Item = (&'static str, Value)> {
    string_fields([
        ("marketplace.description", market.description.as_ref()),
        ("marketplace.version", market.version.as_ref()),
    ])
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
) -> Value {
    let mut obj = Map::new();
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
    manifest_rules.write_fields(&mut obj, Manifest, package_metadata(pkg));
    if let Some(hooks) = hooks {
        obj.insert("hooks".into(), Value::String(hooks));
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

fn build_index_json(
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
            manifest_rules.write_fields(&mut entry, Entry, package_metadata(pkg));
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
}
