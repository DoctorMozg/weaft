//! Standalone linter for installed coding-agent files.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "stdout and stderr carry CLI results and errors"
)]

mod cli;
mod config;
mod context;
mod discovery;
mod emitted;
mod finding;
mod frontmatter;
mod hosts;
mod output;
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

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use clap::Parser;

use cli::Format;

fn main() -> ExitCode {
    let mut args = cli::Args::parse();
    let format = args.format;
    let emitted = args.emitted.take();
    let sourcemap = args.sourcemap.take();
    let options = run::Options::from(args);
    let result = std::env::current_dir()
        .map_err(|error| {
            run::ToolError::new(format!("cannot determine the working directory: {error}"))
        })
        .and_then(|cwd| match emitted.as_deref() {
            None => run::execute(&options, &cwd),
            Some([host, directory]) => run::execute_emitted(
                &options,
                &cwd,
                host,
                Path::new(directory),
                sourcemap.as_deref(),
            ),
            Some(_) => unreachable!("clap enforces two values for --emitted"),
        });

    match result {
        Ok(outcome) => {
            print!("{}", output::render(format, &outcome));
            print_skipped(format, &outcome.skipped);
            ExitCode::from(u8::from(
                outcome
                    .findings
                    .iter()
                    .any(|finding| finding.severity == finding::Severity::Error),
            ))
        },
        Err(error) => {
            report_error(format, error);
            ExitCode::from(2)
        },
    }
}

/// JSON already includes skipped entries in the structured inventory.
fn print_skipped(format: Format, skipped: &[(String, &'static str)]) {
    if matches!(format, Format::Json) {
        return;
    }
    for (path, reason) in skipped {
        let message = format!("skipped {path:?}: {reason}");
        if matches!(format, Format::Github) {
            println!("{}", output::github::neutralize_commands(&message));
        } else {
            println!("{message}");
        }
    }
}

/// Keep fatal JSON output separate from any configuration notices.
fn report_error(format: Format, error: run::ToolError) {
    if matches!(format, Format::Json) {
        let json = output::json::render_error(&error.message);
        if let Err(write_error) = io::stdout().lock().write_all(json.as_bytes()) {
            eprintln!("weaft-lint: {error}");
            eprintln!("weaft-lint: cannot write tool error to stdout: {write_error}");
        }
        return;
    }

    print_diagnostic(format, &error.message);
    if !error.notices.is_empty() {
        let outcome = run::Outcome {
            findings: error.notices,
            files_checked: Vec::new(),
            skipped: Vec::new(),
            sourcemap: None,
        };
        let notices = output::render(format, &outcome);
        if let Err(error) = io::stdout().lock().write_all(notices.as_bytes()) {
            print_diagnostic(
                format,
                &format!("cannot write configuration notices to stdout: {error}"),
            );
        }
    }
}

/// Keep untrusted stderr diagnostics inert when the runner reads them as log lines.
fn print_diagnostic(format: Format, message: &str) {
    if matches!(format, Format::Github) {
        let diagnostic = output::github::neutralize_commands(&format!("weaft-lint: {message}"));
        eprintln!("{diagnostic}");
    } else {
        eprintln!("weaft-lint: {message}");
    }
}
