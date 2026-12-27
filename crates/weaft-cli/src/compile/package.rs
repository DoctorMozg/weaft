//! Package stage: build per-plugin manifests and the per-host marketplace index (ADR-0013).

use super::findings::same_role_finding;
use super::input::CompileInput;
use super::merge::TaggedSpec;
use super::output::CompileOutput;
use super::output::RoleGates;
use std::collections::BTreeSet;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Collection, Marketplace, Plugin, package_root};
use weaft_core::pipeline::emit::EmittedSpec;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules;
use weaft_targets::package::manifest_metadata_advisories;
use weaft_targets::{EmittedFile, PluginPackage, Target};

/// Run `Target::package_files` for a collection's included plugins and append the generated files
/// (with `source: None` for source maps, alignment A10) or validation diagnostics to `out`.
pub(crate) fn package_stage(
    input: &CompileInput<'_>,
    target: &dyn Target,
    out: &mut CompileOutput,
) {
    let Some(collection) = &input.project.collection else {
        return;
    };
    let host = target.capabilities();
    let packages: Vec<PluginPackage<'_>> = collection
        .plugins
        .iter()
        .filter(|plugin| input.filter.includes(Some(&plugin.name)))
        .filter(|plugin| plugin.info.targets.supports(host.id))
        .map(|plugin| plugin_package(plugin, out, false))
        .collect();

    let has_non_empty = packages.iter().any(|pkg| !pkg.is_empty());
    let marketplace = select_marketplace(input, collection, host, has_non_empty, &mut out.diags);

    match target.package_files(host, &packages, marketplace) {
        Ok(files) => {
            if host.id == "claude-code" {
                report_claude_shape_changes(&packages, &mut out.diags);
            }
            out.diags.extend(manifest_metadata_advisories(
                host,
                &packages,
                marketplace,
                &files,
            ));
            append_package_files(out, files);
        },
        Err(diags) => out.diags.extend(diags),
    }
}

// Remove this migration notice after the 0.3.0 release.
fn report_claude_shape_changes(packages: &[PluginPackage<'_>], diags: &mut Vec<Diagnostic>) {
    for package in packages {
        let root = package_root(package.name);
        for (directory, kind) in [("commands", "slash commands"), ("workflows", "workflows")] {
            let prefix = root.join(directory);
            if package.files.iter().any(|path| path.starts_with(&prefix)) {
                diags.push(
                    Diagnostic::warning(
                        &rules::WLP008,
                        format!(
                            "plugin `{}`: `claude-code` now ships native {kind} under `{directory}/`",
                            package.name
                        ),
                    )
                    .with_host("claude-code")
                    .with_plugin(Some(package.name))
                    .with_help(
                        "build into a fresh output directory, bump the plugin version for a versioned marketplace install, and reinstall local copies",
                    ),
                );
            }
        }
    }
}

/// Evaluate each beneficiary's manifest independently of the host's marketplace.
pub(super) fn token_role_package_gates(
    input: &CompileInput<'_>,
    target: &dyn Target,
    out: &mut CompileOutput,
    relevant: &BTreeSet<String>,
    gates: &mut RoleGates,
) {
    let Some(collection) = &input.project.collection else {
        return;
    };
    let packages: Vec<_> = collection
        .plugins
        .iter()
        .filter(|plugin| relevant.contains(&plugin.name))
        .map(|plugin| plugin_package(plugin, out, true))
        .collect();
    let mut index_findings = Vec::new();
    let marketplace = select_marketplace(
        input,
        collection,
        out.host,
        !packages.is_empty(),
        &mut index_findings,
    );
    let mut manifest_findings = Vec::new();
    for package in &packages {
        match target.package_files(out.host, std::slice::from_ref(package), None) {
            Ok(files) => append_package_files(out, files),
            Err(findings) => {
                gates.block_package(package.name);
                manifest_findings.extend(findings);
            },
        }
    }
    if let Some(marketplace) = marketplace.filter(|_| !packages.is_empty()) {
        match target.package_files(out.host, &packages, Some(marketplace)) {
            Ok(mut files) => {
                let index = out.host.package.and_then(|spec| spec.index_path);
                files.retain(|file| {
                    index.is_some_and(|index| file.relative_path == std::path::Path::new(index))
                });
                append_package_files(out, files);
            },
            Err(findings) => {
                // The marketplace is the only input changed in this validation.
                index_findings.extend(findings.into_iter().filter(|finding| {
                    !manifest_findings
                        .iter()
                        .any(|known| same_role_finding(known, finding))
                }));
            },
        }
    }
    gates.host_blocked |= index_findings.iter().any(Diagnostic::is_error);
    out.diags.extend(manifest_findings);
    out.diags.extend(index_findings);
}

fn plugin_package<'a>(
    plugin: &'a Plugin,
    out: &CompileOutput,
    include_planned_companions: bool,
) -> PluginPackage<'a> {
    let name = plugin.name.as_str();
    let icon_path = out
        .companions
        .iter()
        .find(|companion| {
            companion.icon && companion.bytes.is_some() && companion.plugin.as_deref() == Some(name)
        })
        .map(|companion| companion.path.clone());
    let mut files = out.package_paths.get(name).cloned().unwrap_or_default();
    files.extend(icon_path.iter().cloned());
    let mut package = PluginPackage {
        name,
        manifest: &plugin.manifest,
        files,
        icon_path,
        inline: out.inline.get(name).cloned().unwrap_or_default(),
    };
    if out.host.id == "codex" && !package.is_empty() && has_listing_assets(plugin) {
        // Assets can validate a listing pointer, but cannot anchor a package.
        package.files.extend(
            out.companions
                .iter()
                .filter(|file| {
                    file.plugin.as_deref() == Some(name)
                        && (file.bytes.is_some() || (include_planned_companions && !file.reserved))
                })
                .map(|file| file.path.clone())
                .chain(
                    out.assets
                        .iter()
                        .filter(|asset| asset.plugin.as_deref() == Some(name))
                        .map(|asset| asset.dest.clone()),
                ),
        );
    }
    package
}

fn has_listing_assets(plugin: &Plugin) -> bool {
    plugin
        .manifest
        .targets
        .as_ref()
        .and_then(|targets| targets.codex.as_ref())
        .and_then(|codex| codex.interface.as_ref())
        .is_some_and(|interface| interface.logo.is_some() || interface.composer_icon.is_some())
}

fn append_package_files(out: &mut CompileOutput, files: Vec<EmittedFile>) {
    for file in files {
        let contents = String::from_utf8(file.contents)
            .expect("package files are UTF-8 text (manifests and indexes)");
        out.specs.push(TaggedSpec {
            spec: EmittedSpec {
                relative_path: file.relative_path,
                contents,
                merge: false,
                plugin: file.plugin,
            },
            budget: None,
            host_id: out.host.id,
            source: None,
        });
    }
}

fn select_marketplace<'a>(
    input: &CompileInput<'_>,
    collection: &'a Collection,
    host: &HostCapabilities,
    has_non_empty: bool,
    diags: &mut Vec<Diagnostic>,
) -> Option<&'a Marketplace> {
    let has_index = host.package.and_then(|spec| spec.index_path).is_some();
    if input.filter.is_filtered() {
        if has_index {
            diags.push(
                Diagnostic::warning(
                    &rules::WLP013,
                    format!(
                        "no marketplace index written for `{}`: `--plugin` leaves other packages \
                         out of this build",
                        host.id
                    ),
                )
                .with_host(host.id),
            );
        }
        None
    } else if collection.marketplace.is_none() && has_index && has_non_empty {
        diags.push(
            Diagnostic::error(
                &rules::WLP007,
                format!(
                    "`{}` needs `marketplace:` in weaft.yaml to write its marketplace index",
                    host.id
                ),
            )
            .with_host(host.id),
        );
        None
    } else {
        collection.marketplace.as_ref()
    }
}

#[cfg(test)]
#[path = "package_tests.rs"]
mod tests;
