//! Plugin package manifests, marketplace indexes and metadata validation (ADR-0013).

mod json;
mod manifest_rules;
pub(crate) mod mcp;
mod model;
mod syntax;
mod validate;

use crate::emitted::EmittedFile;
use json::{
    build_index_json, build_manifest_json, entry_metadata, hook_pointer, marketplace_metadata,
    mcp_pointer, native_hook_pointer, portable_metadata,
};
use manifest_rules::manifest_rules;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use validate::{validate_marketplace, validate_package};
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Marketplace, package_root};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules;

pub(crate) use manifest_rules::opencode_packages;
pub use model::{InlineArtifact, PluginPackage};
pub(crate) use validate::validate_manifest_values;

/// Collect one grouped warning per unsupported field for a successful package stage.
/// `files` are the manifest, inline and index outputs returned by `Target::package_files`.
#[must_use]
pub fn manifest_metadata_advisories(
    host: &HostCapabilities,
    packages: &[PluginPackage<'_>],
    marketplace: Option<&Marketplace>,
    files: &[EmittedFile],
) -> Vec<Diagnostic> {
    let mut skipped = BTreeMap::<_, BTreeSet<_>>::new();
    let manifest_rules = manifest_rules(host.id);
    if !manifest_rules.is_some_and(|rules| rules.accepts("user_config")) {
        for pkg in packages
            .iter()
            .filter(|pkg| !pkg.manifest.user_config.is_empty())
        {
            skipped.entry("user_config").or_default().insert(pkg.name);
        }
    }
    if let (Some(spec), Some(manifest_rules)) = (host.package, manifest_rules) {
        let writes_index = spec.index_path.is_some_and(|index| {
            files
                .iter()
                .any(|file| file.relative_path == Path::new(index))
        });
        for pkg in manifest_rules.active_packages(packages) {
            let listing = writes_index.then(|| entry_metadata(pkg.manifest));
            for (field, _) in portable_metadata(pkg.manifest).chain(listing.into_iter().flatten()) {
                if !manifest_rules.accepts(field) {
                    skipped.entry(field).or_default().insert(pkg.name);
                }
            }
        }
        if let Some(market) = marketplace.filter(|_| writes_index) {
            for (field, _) in marketplace_metadata(market) {
                if !manifest_rules.accepts(field) {
                    skipped.entry(field).or_default();
                }
            }
        }
    }
    let mut findings: Vec<_> = skipped
        .into_iter()
        .map(|(field, plugins)| skipped_metadata(host, field, plugins))
        .collect();
    if manifest_rules.is_some_and(|rules| rules.accepts("user_config")) {
        findings.extend(packages.iter().filter(|pkg| {
            pkg.is_empty() && !pkg.manifest.user_config.is_empty()
        }).map(|pkg| {
            Diagnostic::warning(
                &rules::WLP023,
                format!(
                    "`{}` skips manifest metadata `user_config` for plugin `{}`: no package is emitted",
                    host.id, pkg.name,
                ),
            ).with_host(host.id).with_plugin(Some(pkg.name))
        }));
    }
    findings
}

fn skipped_metadata(host: &HostCapabilities, field: &str, plugins: BTreeSet<&str>) -> Diagnostic {
    let scope = if plugins.is_empty() {
        " in the marketplace index".to_owned()
    } else {
        let affected = plugins
            .into_iter()
            .map(|name| format!("`{name}`"))
            .collect::<Vec<_>>();
        format!(" for plugins {}", affected.join(", "))
    };
    let mut diagnostic = Diagnostic::warning(
        &rules::WLP023,
        format!("`{}` skips manifest metadata `{field}`{scope}", host.id),
    )
    .with_host(host.id);
    if host.id == "codex" && field == "category" {
        diagnostic = diagnostic
            .with_help("Set `targets.codex.interface.category` for Codex's listing category.");
    }
    diagnostic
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
    if let (Some(_), Some(market)) = (spec.index_path, marketplace) {
        validate_marketplace(host.id, market, &mut errors);
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let mut files = Vec::new();
    if let Some(manifest_path) = spec.manifest_path {
        for pkg in &non_empty {
            let hooks = if pkg.manifest.native_hooks.contains_key(host.id) {
                native_hook_pointer(host, pkg)
            } else if manifest_rules.hooks {
                hook_pointer(host, pkg).map(serde_json::Value::String)
            } else {
                None
            };
            let mcp = mcp_pointer(host, pkg);
            let value = build_manifest_json(pkg, manifest_rules, hooks, mcp);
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

#[cfg(test)]
#[path = "package_tests.rs"]
mod tests;
