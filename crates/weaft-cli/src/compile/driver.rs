//! The per-target compile driver shared by `build`, `preview` and `lint`.
//!
//! The generic pipeline driver: drive resolve → render → map → serialize → emit over every
//! artifact of every unit for one target (ADR-0001).
//!
//! For each artifact the project compiles for this host:
//! - `resolve` decides the disposition. A `Drop` raises one warning naming the artifact and the
//!   host (the matrix-driven drop that replaces v1's hardcoded backend skips) and emits no file.
//! - `Native`/`Fold` flow through `render` (core, with the unit's render context and parameters) →
//!   `map_fields` (core, with the host's transform set) → `Target::frame_artifact` (targets) →
//!   `Target::emit_artifact` (targets, path from the matrix layout). Each emitted file is tagged
//!   with its cell's budget + host id for the byte check.
//!
//! The returned [`TaggedSpec`](super::merge::TaggedSpec)s are merged and byte-checked by
//! `merge_and_check`. Stages read the [`HostRun`] and write only the pieces of the
//! [`HostBuild`] they name, so each finding lands in the order the driver calls its stage.

use super::host_build::{HostBuild, compile_output};
use super::input::CompileInput;
use super::mode::{CompileMode, HostRun};
use super::name_findings::root_name_findings;
use super::output::{CompileFailure, CompileOutput};
use super::units::compile_units;
use weaft_core::diag::Diagnostic;
use weaft_targets::Target;

pub(crate) fn compile_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> Result<CompileOutput, CompileFailure> {
    compile(input, target, CompileMode::Build)
}

pub(crate) fn compile_zip_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> Result<CompileOutput, CompileFailure> {
    compile(input, target, CompileMode::Zip)
}

pub(crate) fn compile_lint_target(
    input: &CompileInput<'_>,
    target: &dyn Target,
) -> Result<CompileOutput, CompileFailure> {
    compile(input, target, CompileMode::Lint)
}

fn compile(
    input: &CompileInput<'_>,
    target: &dyn Target,
    mode: CompileMode,
) -> Result<CompileOutput, CompileFailure> {
    let mut build = HostBuild::new(mode, input.filter);

    let selected = input.select_guarded_artifacts(
        target.capabilities(),
        &mut build.built.diags,
        mode == CompileMode::Lint,
    );
    let scoped = selected.as_ref().map(|project| input.for_project(project));
    let input = scoped.as_ref().unwrap_or(input);
    let run = HostRun {
        input,
        target,
        mode,
    };
    let invalid_condition = mode != CompileMode::Lint && !build.built.diags.is_empty();
    // Queue selected plugins' root name errors before any build render can hide them.
    build.built.diags.extend(root_name_findings(input, target));
    let named =
        !mode.collects_render_errors() && build.built.diags.iter().any(Diagnostic::is_error);
    compile_units(&run, &mut build, named)?;
    if invalid_condition {
        return Err(build.failure(
            input.filter,
            miette::miette!("invalid artifact condition on {}", target.id()),
        ));
    }
    Ok(compile_output(&run, build, named))
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
