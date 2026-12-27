//! `weaft build --zip`: one archive for one host.

use super::codex_manifests::inspect_codex_package_manifests;
use crate::compile::driver::compile_zip_target;
use crate::compile::finish::{discard_hook_route_notices, finish_target};
use crate::compile::input::CompileInput;
use crate::compile::merge::MemberKind;
use crate::console::errln;
use crate::diagnostics::{report, report_param_errors};
use crate::output::archive::inventory::{
    ArchiveOrigin, EntryKind, validate_inventory_with_origins,
};
use crate::output::archive::{ArchiveEntry, publish_archive};
use std::path::Path;
use std::process::ExitCode;
use weaft_core::diag::Diagnostic;
use weaft_targets::Target;

pub(super) fn build_zip(
    input: &CompileInput<'_>,
    target: &dyn Target,
    out: &Path,
) -> miette::Result<ExitCode> {
    let compiled = match compile_zip_target(input, target) {
        Ok(compiled) => compiled,
        Err(failure) => {
            // Project-load warnings and retained findings would otherwise be lost behind it.
            let mut diags = input.project.warnings.clone();
            diags.extend(failure.diags);
            report(&diags);
            report_param_errors(&failure.param_errors);
            return Err(failure.error);
        },
    };
    // Check original path spellings before merge normalizes separators.
    let archive_paths = validate_inventory_with_origins(compiled.claims().map(|claim| {
        (
            claim.path,
            EntryKind::File,
            Some(ArchiveOrigin {
                authored: claim.authored.unwrap_or("generated output"),
                companion: claim.companion,
                provenance: claim.provenance,
            }),
        )
    }));
    let (members, target_diags) = finish_target(compiled, input.filter);
    let mut diags = input.project.warnings.clone();
    diags.extend(target_diags);
    if target.id() == "codex" && input.project.is_collection() {
        diags.extend(inspect_codex_package_manifests(&members, None).conflicts);
    }
    if archive_paths.is_err() || diags.iter().any(Diagnostic::is_error) {
        discard_hook_route_notices(&mut diags);
    }
    let tally = report(&diags);
    archive_paths?;
    if tally.has_errors() {
        return Ok(ExitCode::FAILURE);
    }

    let entries: Vec<_> = members
        .into_iter()
        .map(|(path, member)| {
            match member.kind {
                MemberKind::LegacyAsset(source)
                | MemberKind::Companion {
                    stream_source: Some(source),
                    ..
                } => ArchiveEntry::file(path, source),
                _ => ArchiveEntry::bytes(path, member.contents),
            }
            .with_mode(member.mode)
        })
        .collect();
    let archive = out.join(format!("{}.zip", target.id()));
    publish_archive(&archive, &entries)?;
    errln!("built {} file(s) → {}", entries.len(), archive.display());
    Ok(ExitCode::SUCCESS)
}
