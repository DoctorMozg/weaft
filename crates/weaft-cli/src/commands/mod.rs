//! One module per CLI subcommand.

pub mod antigravity;
pub mod build;
pub mod bundle_source;
pub mod import_claude;
pub mod init;
pub mod lint;
pub mod preview;
pub mod targets;
pub mod tokens;

#[cfg(test)]
mod antigravity_candidate_tests;
