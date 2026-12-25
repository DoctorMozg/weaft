//! Error types and cause checks shared by every render stage.

use crate::diag::WeftError;
use minijinja::{Error, ErrorKind};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
#[error("{}", weaft_hosts::rules::WLP019.code())]
pub(super) struct RawVariantInclude;

pub fn is_raw_variant_include(error: &WeftError) -> bool {
    has_cause::<RawVariantInclude>(error)
}

pub fn is_operation_failure(error: &WeftError) -> bool {
    has_cause::<OperationFailure>(error)
}

pub(super) fn has_cause<E: std::error::Error + 'static>(error: &WeftError) -> bool {
    let mut cause: &(dyn std::error::Error + 'static) = error;
    while let Some(source) = cause.source() {
        if source.is::<E>() {
            return true;
        }
        cause = source;
    }
    false
}

pub(super) fn raw_variant_error(name: &str, target: &Path) -> Error {
    Error::new(
        ErrorKind::InvalidOperation,
        format!(
            "use a separate include path for raw variant templates: `{name}` resolves to `{}`",
            target.display()
        ),
    )
    .with_source(RawVariantInclude)
}

pub(super) fn variant_label<'a>(root: &Path, target: &'a Path) -> &'a Path {
    target.strip_prefix(root).unwrap_or(target)
}

pub(super) fn render_error(host: &'static str, label: &str, source: Error) -> WeftError {
    WeftError::Render {
        host,
        artifact: label.to_owned(),
        source: Box::new(source),
    }
}

#[derive(Debug, thiserror::Error)]
#[error("portable operation failed")]
pub(crate) struct OperationFailure;

pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidOperation, message.into()).with_source(OperationFailure)
}

pub(crate) fn check_name(kind: &str, name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.contains(['\\', ':'])
        || name.split('/').any(|s| matches!(s, "" | "." | ".."))
        || (kind != "asset" && name.contains('/'))
    {
        return Err(invalid(format!("invalid {kind} reference {name:?}")));
    }
    Ok(())
}
