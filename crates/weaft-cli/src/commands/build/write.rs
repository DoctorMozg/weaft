//! Write a host's planned files under the output directory, source map last.

use super::plan::HostPlan;
use crate::compile::merge::{Member, MemberKind};
use crate::output::containment;
use crate::output::{write_file, write_member};
use crate::paths::filesystem_member_path;
use miette::{IntoDiagnostic, WrapErr};
use std::io::ErrorKind;
use std::path::Path;
use weaft_hosts::sourcemap::{SourceMap, SourceMapFile, VERSION, fnv1a64_hex, sidecar_path};

pub(super) fn inspect_declared_destinations(
    plan: &HostPlan,
    out: &Path,
    host: &str,
) -> miette::Result<Option<weaft_core::diag::Diagnostic>> {
    if !plan.has_declared_files() || plan.hooks.carries_hooks() {
        return Ok(None);
    }
    for path in plan.members.keys() {
        if let Some(diag) = containment::inspect(out, &Path::new(host).join(path), host)? {
            return Ok(Some(diag));
        }
    }
    containment::inspect(out, &sidecar_path(Path::new(""), host), host)
}

/// Invalidate the old map before writing, and publish the new one after all member writes.
/// A `contained` host (one that carries hooks) never writes through a link (ADR-0027 D6).
pub(super) fn write_plan(
    plan: HostPlan,
    host_id: &str,
    out: &Path,
    sourcemap: bool,
) -> miette::Result<usize> {
    let contained = plan.hooks.carries_hooks() || plan.has_declared_files();
    let HostPlan {
        members, omitted, ..
    } = plan;
    // Assets are read one by one below; an unreadable one must not leave a half-written host.
    members.values().try_for_each(Member::check_readable)?;
    let relative_sidecar = sidecar_path(Path::new(""), host_id);
    let sidecar = out.join(&relative_sidecar);
    remove_sidecar(&sidecar)?;

    let target_dir = out.join(host_id);
    // A published host keeps its directory even when every file drops (e.g. all hooks withdrawn).
    if contained {
        containment::create_dirs(out, Path::new(host_id))?;
    } else {
        std::fs::create_dir_all(&target_dir)
            .into_diagnostic()
            .wrap_err_with(|| format!("creating {}", target_dir.display()))?;
    }
    let mut files = Vec::new();
    let count = members.len();
    for (path, member) in members {
        let bytes = member.bytes()?;
        if contained {
            containment::write(&target_dir, &path, &bytes, member.mode)?;
        } else {
            write_member(&target_dir, &path, &bytes, member.mode)?;
        }
        if sourcemap && !matches!(member.kind, MemberKind::LegacyAsset(_)) {
            files.push(SourceMapFile {
                path: filesystem_member_path(&path),
                fnv1a64: fnv1a64_hex(&bytes),
                sources: member.sources,
            });
        }
    }

    if sourcemap && count != 0 {
        let map = SourceMap {
            version: VERSION,
            files,
            omitted,
        };
        let json = map.to_json();
        if contained {
            containment::write(out, &relative_sidecar, json.as_bytes(), 0o644)
        } else {
            write_file(out, &relative_sidecar, json.as_bytes())
        }
        .wrap_err_with(|| format!("writing source map {}", sidecar.display()))?;
    }

    Ok(count)
}

/// A fresh output tree has no sidecar to invalidate.
fn remove_sidecar(path: &Path) -> miette::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(())
        },
        result => result
            .into_diagnostic()
            .wrap_err_with(|| format!("removing source map {}", path.display())),
    }
}
