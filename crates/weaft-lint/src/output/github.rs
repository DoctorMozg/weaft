//! GitHub Actions annotations followed by a human-readable log.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::finding::Finding;
use crate::run::Outcome;

/// Annotate each distinct problem once, and keep the text log available when GitHub caps the number
/// of annotations.
pub fn render(outcome: &Outcome) -> String {
    let mut output = String::new();
    let mut written = HashSet::new();
    for finding in &outcome.findings {
        let mut annotation = String::new();
        write_annotation(&mut annotation, finding).expect("writing to a String is infallible");
        if !written.contains(&annotation) {
            output.push_str(&annotation);
            written.insert(annotation);
        }
    }
    output.push_str(&neutralize_commands(&super::text::render(outcome)));
    output
}

/// Keep diagnostic content from being interpreted as a GitHub workflow command.
pub fn neutralize_commands(log: &str) -> String {
    let log = log.replace("##[", "##\\[");
    let mut output = String::with_capacity(log.len());
    for line in log.split_inclusive(['\r', '\n']) {
        let content = line.trim_start();
        if content.starts_with("::") {
            let indentation = &line[..line.len() - content.len()];
            output.push_str(indentation);
            output.push('\\');
            output.push_str(content);
        } else {
            output.push_str(line);
        }
    }
    output
}

/// Omit location properties when the finding has no such coordinate.
fn write_annotation(output: &mut String, finding: &Finding) -> std::fmt::Result {
    let severity = finding.severity.as_str();
    let path = escape_property(&finding.path);
    let title = escape_property(&finding.rule().to_string());
    let message = escape_message(&finding.message);

    write!(output, "::{severity} file={path}")?;
    if let Some(line) = finding.line {
        write!(output, ",line={line}")?;
    }
    if let Some(column) = finding.column {
        write!(output, ",col={column}")?;
    }
    writeln!(output, ",title={title}::{message}")
}

/// Encode percent signs first so the other replacements are escaped once.
fn escape_message(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Protect the separators GitHub interprets within a command's property list.
fn escape_property(value: &str) -> String {
    escape_message(value)
        .replace(':', "%3A")
        .replace(',', "%2C")
}
