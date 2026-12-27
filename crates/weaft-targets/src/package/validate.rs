//! Package and marketplace validation, run before any manifest is written.

use super::manifest_rules::{ManifestRules, codex_asset_fields, codex_interface};
use super::model::PluginPackage;
use super::syntax::{is_valid_https_url, is_valid_semver, is_valid_url};
use std::path::Path;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{CodexInterface, Marketplace, package_root};
use weaft_core::plugin::is_kebab_name;
use weaft_hosts::rules;

pub(super) fn validate_package(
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
    for (field, path) in codex_asset_fields(interface) {
        validate_codex_asset(pkg, host_id, field, path, errors);
    }
}

fn validate_codex_asset(
    pkg: &PluginPackage<'_>,
    host: &str,
    field: &str,
    path: &str,
    errors: &mut Vec<Diagnostic>,
) {
    let reason = if path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        "must be a package-relative path using forward slashes"
    } else if !Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["png", "jpg", "jpeg", "webp", "svg"]
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
    {
        "must reference a PNG, JPEG, WebP or SVG file"
    } else if !pkg.files.contains(&package_root(pkg.name).join(path)) {
        "is missing from the package inventory"
    } else {
        return;
    };
    errors.push(invalid_metadata(
        pkg,
        host,
        field,
        &format!("{path:?} {reason}"),
    ));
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

/// Check the marketplace name and version before an index is written for `host_id`.
pub(super) fn validate_marketplace(
    host_id: &str,
    market: &Marketplace,
    errors: &mut Vec<Diagnostic>,
) {
    if let Some(version) = market.version.as_deref().filter(|v| !is_valid_semver(v)) {
        errors.push(Diagnostic::error(
            &rules::WLP006,
            format!("invalid `marketplace.version` `{version}` for `{host_id}` index: must be semver (MAJOR.MINOR.PATCH)"),
        ).with_host(host_id));
    }
    if !is_kebab_name(&market.name) {
        errors.push(
            Diagnostic::error(
                &rules::WLP006,
                format!(
                    "invalid `marketplace.name` `{}` for `{host_id}` index: must be kebab-case",
                    market.name
                ),
            )
            .with_host(host_id),
        );
    }
}
