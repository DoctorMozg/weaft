//! What one host's build will write, worked out before anything touches the output directory.

use super::codex_manifests::inspect_codex_package_manifests;
use crate::compile::driver::compile_target;
use crate::compile::finish::{discard_hook_route_notices, finish_target};
use crate::compile::hook_outputs::HookOutputs;
use crate::compile::input::CompileInput;
use crate::compile::merge::Member;
use crate::compile::output::{CompileFailure, DECLARED_PACKAGE_FILE_KIND};
use crate::compile::withhold::withholds_target;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_hosts::sourcemap::SourceMapOmitted;
use weaft_targets::Target;

/// One host's files and the stale-output gate that must pass before they are written.
pub(super) struct HostPlan {
    pub(super) members: BTreeMap<PathBuf, Member>,
    pub(super) omitted: Vec<SourceMapOmitted>,
    pub(super) hooks: HookOutputs,
}

impl HostPlan {
    pub(super) fn has_declared_files(&self) -> bool {
        self.members.values().any(|member| {
            member
                .sources
                .iter()
                .any(|source| source.kind == DECLARED_PACKAGE_FILE_KIND)
        })
    }
}

/// Whether a compiled host may be written.
pub(super) enum HostOutcome {
    Ready(HostPlan),
    /// An error among the findings keeps the host out of the output.
    Withheld,
    /// Existing package manifests could not be read, so conflicts stay unknown.
    InspectionFailed(Vec<miette::Report>),
}

pub(super) struct HostResult {
    pub(super) diags: Vec<Diagnostic>,
    pub(super) outcome: HostOutcome,
}

/// Compile `target` and decide whether its files may be written to `out`.
pub(super) fn plan_host(
    input: &CompileInput<'_>,
    target: &dyn Target,
    out: &Path,
) -> Result<HostResult, CompileFailure> {
    let mut compiled = compile_target(input, target)?;
    let omitted = std::mem::take(&mut compiled.omitted);
    let hooks = HookOutputs::capture(&compiled, input.project, input.filter);
    let (members, mut diags) = finish_target(compiled, input.filter);
    let mut inspection_errors = Vec::new();
    if target.id() == "codex" && input.project.is_collection() {
        let inspection =
            inspect_codex_package_manifests(&members, Some((&out.join(target.id()), input)));
        inspection_errors = inspection.errors;
        if !inspection.conflicts.is_empty() || !inspection_errors.is_empty() {
            discard_hook_route_notices(&mut diags);
            diags.extend(inspection.conflicts);
        }
    }
    let outcome = if !inspection_errors.is_empty() {
        HostOutcome::InspectionFailed(inspection_errors)
    } else if withholds_target(&diags) {
        HostOutcome::Withheld
    } else {
        HostOutcome::Ready(HostPlan {
            members,
            omitted,
            hooks,
        })
    };
    Ok(HostResult { diags, outcome })
}
