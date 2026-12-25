//! Write a host's planned files under the output directory, source map last.

use super::Args;
use super::plan::HostPlan;
use crate::compile::merge::MemberKind;
use crate::output::containment;
use crate::output::{write_file, write_member};
use crate::paths::filesystem_member_path;
use miette::{IntoDiagnostic, WrapErr};
use std::io::ErrorKind;
use std::path::Path;
use weaft_hosts::sourcemap::{SourceMap, SourceMapFile, VERSION, fnv1a64_hex, sidecar_path};
use weaft_targets::Target;

/// Invalidate the old map before writing, and publish the new one after all member writes.
/// A `contained` host (one that carries hooks) never writes through a link (ADR-0027 D6).
pub(super) fn write_plan(
    target: &dyn Target,
    args: &Args,
    plan: HostPlan,
) -> miette::Result<usize> {
    let HostPlan {
        members,
        omitted,
        hooks,
    } = plan;
    let contained = hooks.carries_hooks();
    let relative_sidecar = sidecar_path(Path::new(""), target.id());
    let sidecar = args.out.join(&relative_sidecar);
    remove_sidecar(&sidecar)?;

    let target_dir = args.out.join(target.id());
    // A published host keeps its directory even when every file drops (e.g. all hooks withdrawn).
    if contained {
        containment::create_dirs(&args.out, Path::new(target.id()))?;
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
        if args.sourcemap && !matches!(member.kind, MemberKind::LegacyAsset(_)) {
            files.push(SourceMapFile {
                path: filesystem_member_path(&path),
                fnv1a64: fnv1a64_hex(&bytes),
                sources: member.sources,
            });
        }
    }

    if args.sourcemap && count != 0 {
        let map = SourceMap {
            version: VERSION,
            files,
            omitted,
        };
        let json = map.to_json();
        if contained {
            containment::write(&args.out, &relative_sidecar, json.as_bytes(), 0o644)
        } else {
            write_file(&args.out, &relative_sidecar, json.as_bytes())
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
