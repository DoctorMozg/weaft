use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use clap::Parser;

use crate::cli::Format;
use crate::{cli, error, finding, output, run};

pub fn main() -> ExitCode {
    let mut args = cli::Args::parse();
    let format = args.format;
    let emitted = args.emitted.take();
    let sourcemap = args.sourcemap.take();
    let options = run::Options::from(args);
    let result = std::env::current_dir()
        .map_err(|error| {
            error::ToolError::new(format!("cannot determine the working directory: {error}"))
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
            write_text(io::stdout(), &output::render(format, &outcome));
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
            let message = output::github::neutralize_commands(&message);
            write_text(io::stdout(), &format!("{message}\n"));
        } else {
            write_text(io::stdout(), &format!("{message}\n"));
        }
    }
}

/// Keep fatal JSON output separate from any configuration notices.
fn report_error(format: Format, error: error::ToolError) {
    if matches!(format, Format::Json) {
        let json = output::json::render_error(&error.message);
        if let Err(write_error) = try_write(io::stdout(), &json) {
            print_diagnostic(format, &error.to_string());
            print_diagnostic(
                format,
                &format!("cannot write tool error to stdout: {write_error}"),
            );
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
        if let Err(error) = try_write(io::stdout(), &notices) {
            print_diagnostic(
                format,
                &format!("cannot write configuration notices to stdout: {error}"),
            );
        }
    }
}

/// Keep untrusted stderr diagnostics inert when the runner reads them as log lines.
fn print_diagnostic(format: Format, message: &str) {
    let mut diagnostic = format!("weaft-lint: {message}\n");
    if matches!(format, Format::Github) {
        diagnostic = output::github::neutralize_commands(&diagnostic);
    }
    write_text(io::stderr(), &diagnostic);
}

/// Write `text`, panicking like `print!` when it cannot be written.
fn write_text(stream: impl Write, text: &str) {
    if let Err(error) = try_write(stream, text) {
        panic!("failed printing: {error}");
    }
}

/// A reader that leaves early, as `| head` does, is not an error.
fn try_write(mut stream: impl Write, text: &str) -> io::Result<()> {
    match stream.write_all(text.as_bytes()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}
