//! Shared host-native lint engine for the weaft workspace.
//! The Rust integration API does not have a stability guarantee.

mod cli;
mod cli_runner;
mod config;
mod context;
mod discovery;
mod embedded;
mod emitted;
mod error;
mod evidence;
mod file_kind;
mod finding;
mod frontmatter;
mod hosts;
mod inventory;
mod markdown;
mod output;
mod paths;
#[cfg(test)]
mod reference;
mod rules;
mod run;
mod sourcemap;
mod spec;
#[cfg(test)]
mod spec_tests;
mod walk;

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
#[expect(
    dead_code,
    reason = "unit tests share the fixture but cannot invoke its CLI helper"
)]
mod test_tree;

#[doc(hidden)]
pub use cli_runner::main as cli_main;

pub use embedded::{
    CompiledFile, CompilerInput, check_authored, check_authored_companions,
    check_rendered_skill_paths, lint_compiled,
};
pub use evidence::AssetEvidence;
pub use finding::{Finding, Severity};
