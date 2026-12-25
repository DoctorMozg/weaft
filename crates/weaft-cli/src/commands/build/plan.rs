//! What one host's build will write, worked out before anything touches the output directory.

use super::codex_manifests::inspect_codex_package_manifests;
use super::report_build_diagnostics;
use crate::compile::hook_outputs::HookOutputs;
use crate::compile::input::CompileInput;
use crate::compile::merge::Member;
use crate::compile::output::CompileOutput;
use crate::compile::pipeline::{compile_target, discard_hook_route_notices, finish_target};
use crate::compile::withhold::withholds_target;
use crate::diagnostics::report_param_errors;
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
    /// Compile `target` and collect its findings. `None` means the host is withheld or failed
    /// inspection, with every finding already recorded.
    pub(super) fn compute(
        input: &CompileInput<'_>,
        target: &dyn Target,
        out: &Path,
        all_diags: &mut Vec<Diagnostic>,
        inspection_failed: &mut bool,
    ) -> miette::Result<Option<Self>> {
        let Some(mut compiled) = compile_host(input, target, all_diags)? else {
            return Ok(None);
        };
        let omitted = std::mem::take(&mut compiled.omitted);
        let hooks = HookOutputs::capture(&compiled, input.project, input.filter);
        let (members, mut target_diags) = finish_target(compiled, input.filter);
        let mut inspection_errors = Vec::new();
        if target.id() == "codex" && input.project.is_collection() {
            let inspection =
                inspect_codex_package_manifests(&members, Some((&out.join(target.id()), input)));
            inspection_errors = inspection.errors;
            if !inspection.conflicts.is_empty() || !inspection_errors.is_empty() {
                discard_hook_route_notices(&mut target_diags);
                target_diags.extend(inspection.conflicts);
            }
        }
        let withhold = withholds_target(&target_diags);
        all_diags.extend(target_diags);
        if !inspection_errors.is_empty() {
            *inspection_failed = true;
            for error in inspection_errors {
                eprintln!("{error:?}");
            }
            return Ok(None);
        }
        if withhold {
            return Ok(None);
        }
        Ok(Some(Self {
            members,
            omitted,
            hooks,
        }))
    }
}

/// Compile one host. When its retained findings already withhold it, print the compile error
/// beside them and let later hosts build; otherwise the error stops the build (ADR-0031 D4).
fn compile_host(
    input: &CompileInput<'_>,
    target: &dyn Target,
    all_diags: &mut Vec<Diagnostic>,
) -> miette::Result<Option<CompileOutput>> {
    let failure = match compile_target(input, target) {
        Ok(compiled) => return Ok(Some(compiled)),
        Err(failure) => failure,
    };
    let withholds = failure.withholds();
    all_diags.extend(failure.diags);
    if !withholds {
        report_build_diagnostics(all_diags);
    }
    report_param_errors(&failure.param_errors);
    if withholds {
        eprintln!("{:?}", failure.error);
        Ok(None)
    } else {
        Err(failure.error)
    }
}
