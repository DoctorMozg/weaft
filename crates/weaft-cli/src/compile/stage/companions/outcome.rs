//! What a companion's render produced, and the findings or omissions it leaves behind.

use crate::compile::findings::{companion_error, nested_render_error};
use crate::compile::mode::CompileMode;
use crate::compile::state::{Built, retain_dependency_parameter_error};
use crate::paths::filesystem_member_path;
use std::path::Path;
use weaft_core::companions::CompanionFinding;
use weaft_core::diag::WeftError;
use weaft_core::render::{self, CompanionRender};
use weaft_hosts::sourcemap::SourceMapOmitted;

pub(in crate::compile) struct RenderedCompanion {
    pub(in crate::compile) bytes: Vec<u8>,
    pub(in crate::compile) findings: Vec<CompanionFinding>,
}

/// Where a companion renders to, for the findings and omissions about it.
pub(in crate::compile) struct RenderedAt<'a> {
    pub(in crate::compile) path: &'a Path,
    pub(in crate::compile) source_path: &'a str,
    pub(in crate::compile) host: &'static str,
    pub(in crate::compile) plugin: Option<&'a str>,
}

/// Turn a companion render into its bytes, an omission or a finding, per the compile's mode.
pub(in crate::compile) fn handle_companion_render(
    mode: CompileMode,
    built: &mut Built,
    result: Result<CompanionRender, WeftError>,
    relevant: bool,
    at: &RenderedAt<'_>,
) -> miette::Result<Option<RenderedCompanion>> {
    match result {
        Ok(CompanionRender::Emitted { bytes, findings }) => {
            Ok(Some(RenderedCompanion { bytes, findings }))
        },
        Ok(CompanionRender::Omitted { when }) => {
            built.emissions.push_omitted(SourceMapOmitted {
                path: filesystem_member_path(at.path),
                source_path: at.source_path.to_owned(),
                when,
            });
            Ok(None)
        },
        Err(error) if retain_dependency_parameter_error(built.tokens.as_mut(), &error) => Ok(None),
        Err(error) => {
            let diagnose = mode.collects_render_errors() || render::is_raw_variant_include(&error);
            if relevant && (diagnose || nested_render_error(&error).is_some()) {
                built
                    .diags
                    .push(companion_error(&error, at.host, at.source_path).with_plugin(at.plugin));
            }
            if diagnose {
                Ok(None)
            } else {
                Err(error.into())
            }
        },
    }
}
