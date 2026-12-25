//! Hard failures are [`WeftError`]; lint findings are collected as [`Diagnostic`]s with a
//! [`Severity`].

mod error;
mod field_path;
mod finding;

pub(crate) use error::known_targets_help;
pub use error::{HookSourceError, WeftError};
pub use field_path::FieldPath;
pub(crate) use finding::project_relative;
pub use finding::{ArtifactRef, Diagnostic, Severity};
