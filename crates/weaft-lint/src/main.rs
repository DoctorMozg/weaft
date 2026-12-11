//! Standalone linter for installed coding-agent files.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "stdout and stderr carry CLI results and errors"
)]

mod cli;
mod context;
mod discovery;
mod finding;
mod frontmatter;
mod hosts;
mod output;
#[cfg(test)]
mod reference;
mod rules;
mod run;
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

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let options = run::Options::from(cli::Args::parse());
    let result = std::env::current_dir()
        .map_err(|error| {
            run::ToolError::new(format!("cannot determine the working directory: {error}"))
        })
        .and_then(|cwd| run::execute(&options, &cwd));

    match result {
        Ok(outcome) => {
            print!("{}", output::text::render(&outcome));
            ExitCode::from(u8::from(
                outcome
                    .findings
                    .iter()
                    .any(|finding| finding.severity == finding::Severity::Error),
            ))
        },
        Err(error) => {
            eprintln!("weaft-lint: {error}");
            ExitCode::from(2)
        },
    }
}
