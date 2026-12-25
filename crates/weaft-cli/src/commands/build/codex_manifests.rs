//! Retained Codex package manifests that would compete with a collection's staged ones.

use crate::compile::merge::Member;
use crate::compile::pipeline::CompileInput;
use crate::paths::filesystem_member_path;
use miette::{IntoDiagnostic, WrapErr};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_hosts::rules;

pub(super) struct CodexManifestInspection {
    pub(super) conflicts: Vec<Diagnostic>,
    pub(super) errors: Vec<miette::Report>,
}

#[derive(Default)]
struct CodexPackageCandidate {
    staged_conflict: bool,
    required_directory: bool,
}

pub(super) fn inspect_codex_package_manifests(
    members: &BTreeMap<PathBuf, Member>,
    retained: Option<(&Path, &CompileInput<'_>)>,
) -> CodexManifestInspection {
    let mut candidates = staged_codex_packages(members);
    let mut errors = Vec::new();
    let packages = retained.and_then(|(host_output, input)| {
        // HookOutputs can check any selected plugin, including one with no staged members.
        if let Some(collection) = &input.project.collection {
            for plugin in &collection.plugins {
                if input.filter.includes(Some(&plugin.name)) {
                    candidates
                        .entry(plugin.name.as_str().into())
                        .or_default()
                        .required_directory = true;
                }
            }
        }
        let full_scan = !input.filter.is_filtered();
        match inspect_codex_package_parent(host_output, full_scan, !candidates.is_empty()) {
            Ok(Some(packages)) => {
                if full_scan {
                    collect_retained_codex_packages(&packages, &mut candidates, &mut errors);
                }
                Some(packages)
            },
            Ok(None) => None,
            Err(error) => {
                errors.push(error);
                None
            },
        }
    });

    let mut conflicts = Vec::new();
    for (plugin, candidate) in candidates {
        let relative = Path::new("plugins").join(&plugin).join("plugin.json");
        let existing = packages.as_ref().is_some_and(|packages| {
            match inspect_codex_package(&packages.join(&plugin), &candidate) {
                Ok(found) => found,
                Err(error) => {
                    errors.push(error);
                    false
                },
            }
        });
        if candidate.staged_conflict || existing {
            let path = filesystem_member_path(&relative);
            let mut diagnostic = Diagnostic::error(
                &rules::WLP002,
                format!(
                    "codex: `{path}` conflicts with the Legacy .codex-plugin/plugin.json manifest"
                ),
            )
            .with_host("codex")
            .with_plugin(plugin.to_str());
            if existing {
                diagnostic = diagnostic.with_help("Build into a fresh directory with `--out`.");
            }
            conflicts.push(diagnostic);
        }
    }
    CodexManifestInspection { conflicts, errors }
}

fn staged_codex_packages(
    members: &BTreeMap<PathBuf, Member>,
) -> BTreeMap<OsString, CodexPackageCandidate> {
    let mut candidates = BTreeMap::<OsString, CodexPackageCandidate>::new();
    for path in members.keys() {
        let Ok(relative) = path.strip_prefix("plugins") else {
            continue;
        };
        let mut components = relative.components();
        let Some(std::path::Component::Normal(plugin)) = components.next() else {
            continue;
        };
        if components.as_path().as_os_str().is_empty() {
            continue;
        }
        let candidate = candidates.entry(plugin.to_owned()).or_default();
        candidate.required_directory = true;
        candidate.staged_conflict |= components.as_path().starts_with("plugin.json");
    }
    candidates
}

fn inspect_codex_package_parent(
    host: &Path,
    full_scan: bool,
    has_candidates: bool,
) -> miette::Result<Option<PathBuf>> {
    let host_exists = match codex_directory_exists(host, true) {
        // Leave a regular-file --out to the shared destination check.
        Err(error)
            if error.kind() == ErrorKind::NotADirectory
                && host.parent().is_some_and(Path::is_file) =>
        {
            return Ok(None);
        },
        result => result
            .into_diagnostic()
            .wrap_err_with(|| format!("inspecting Codex directory {}", host.display()))?,
    };
    if !host_exists || !(full_scan || has_candidates) {
        return Ok(None);
    }

    let packages = host.join("plugins");
    match codex_directory_exists(&packages, true) {
        Ok(exists) => Ok(exists.then_some(packages)),
        Err(error) => {
            let operation = if full_scan && is_symlink_loop(&error) {
                "listing retained Codex packages in"
            } else {
                "inspecting Codex directory"
            };
            Err(error)
                .into_diagnostic()
                .wrap_err_with(|| format!("{operation} {}", packages.display()))
        },
    }
}

fn collect_retained_codex_packages(
    packages: &Path,
    candidates: &mut BTreeMap<OsString, CodexPackageCandidate>,
    errors: &mut Vec<miette::Report>,
) {
    let listing = || format!("listing retained Codex packages in {}", packages.display());
    match std::fs::read_dir(packages)
        .into_diagnostic()
        .wrap_err_with(listing)
    {
        Ok(entries) => {
            for entry in entries {
                match entry.into_diagnostic().wrap_err_with(listing) {
                    Ok(entry) => {
                        candidates.entry(entry.file_name()).or_default();
                    },
                    Err(error) => errors.push(error),
                }
            }
        },
        Err(error) => errors.push(error),
    }
}

fn inspect_codex_package(
    package: &Path,
    candidate: &CodexPackageCandidate,
) -> miette::Result<bool> {
    let manifest = package.join("plugin.json");
    let checking_manifest = || format!("checking Codex package manifest {}", manifest.display());
    match codex_directory_exists(package, candidate.required_directory) {
        Ok(true) if !candidate.staged_conflict => match std::fs::symlink_metadata(&manifest) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error)
                .into_diagnostic()
                .wrap_err_with(checking_manifest),
        },
        Ok(_) => Ok(false),
        Err(error) if is_symlink_loop(&error) => Err(error)
            .into_diagnostic()
            .wrap_err_with(checking_manifest),
        Err(error) => Err(error)
            .into_diagnostic()
            .wrap_err_with(|| format!("inspecting Codex directory {}", package.display())),
    }
}

fn codex_directory_exists(path: &Path, required: bool) -> std::io::Result<bool> {
    let entry = match std::fs::symlink_metadata(path) {
        Ok(entry) => entry,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let resolved = if entry.is_symlink() {
        std::fs::metadata(path)?
    } else {
        entry
    };
    if resolved.is_dir() {
        Ok(true)
    } else if !required {
        Ok(false)
    } else {
        Err(ErrorKind::NotADirectory.into())
    }
}

fn is_symlink_loop(error: &std::io::Error) -> bool {
    let eloop = if cfg!(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )) {
        40
    } else if cfg!(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    )) {
        62
    } else {
        return false;
    };
    error.raw_os_error() == Some(eloop)
}

#[cfg(test)]
#[path = "codex_manifests_tests.rs"]
mod tests;
