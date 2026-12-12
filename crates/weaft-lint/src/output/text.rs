//! Human-readable text diagnostics.

use std::fmt::Write as _;

use crate::finding::{Finding, Severity, Source};
use crate::run::Outcome;

/// Render findings followed by a summary of the checked inventory.
pub fn render(outcome: &Outcome) -> String {
    let files = outcome.files_checked.len();
    let file_suffix = plural_suffix(files);
    if outcome.findings.is_empty() {
        return format!("{files} file{file_suffix} checked, no issues\n");
    }

    let mut text = String::new();
    let mut errors = 0;
    for finding in &outcome.findings {
        write_finding(&mut text, finding);
        errors += usize::from(finding.severity == Severity::Error);
    }
    let warnings = outcome.findings.len() - errors;
    writeln!(
        text,
        "{errors} error{}, {warnings} warning{} in {files} file{file_suffix}",
        plural_suffix(errors),
        plural_suffix(warnings),
    )
    .expect("writing text to a String is infallible");
    text
}

/// Keep diagnostic messages and continuation lines ahead of their source coordinates.
fn write_finding(text: &mut String, finding: &Finding) {
    let mut lines = finding.message.lines();
    let first = lines.next().unwrap_or_default();
    writeln!(
        text,
        "{}[{}]: {first}",
        finding.severity.as_str(),
        finding.rule()
    )
    .expect("writing text to a String is infallible");
    for line in lines {
        writeln!(text, "  {line}").expect("writing text to a String is infallible");
    }

    write!(text, "  --> {}", finding.path).expect("writing text to a String is infallible");
    if let Some(line) = finding.line {
        write!(text, ":{line}").expect("writing text to a String is infallible");
        if let Some(column) = finding.column {
            write!(text, ":{column}").expect("writing text to a String is infallible");
        }
    }
    write_sources(text, &finding.sources);
    text.push('\n');
    if let Some(help) = &finding.help {
        writeln!(text, "  help: {help}").expect("writing text to a String is infallible");
    }
}

/// Source paths are sidecar strings, so escape control characters in the human log.
fn write_sources(text: &mut String, sources: &[Source]) {
    if let [first, rest @ ..] = sources {
        write!(text, " from {}", first.source_path.escape_debug())
            .expect("writing text to a String is infallible");
        for source in rest {
            write!(text, ", {}", source.source_path.escape_debug())
                .expect("writing text to a String is infallible");
        }
        text.push_str(" (relative to the weaft project root)");
    }
}

/// Add the plural suffix for any count other than one.
const fn plural_suffix(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use super::render;
    use crate::discovery::FileKind;
    use crate::finding::{Finding, Severity};
    use crate::hosts::rules::WLS004;
    use crate::run::Outcome;

    #[test]
    fn multiline_message_precedes_location_without_column_and_help() {
        let path = ".claude/agents/example.md";
        let finding = Finding::new(
            &WLS004,
            Severity::Error,
            path,
            "Invalid YAML\nUnexpected token in frontmatter",
        )
        .at(Some(4), None)
        .with_help("Fix the YAML frontmatter.");
        let outcome = Outcome {
            findings: vec![finding],
            files_checked: vec![(path.to_owned(), FileKind::ClaudeSubagent)],
            skipped: Vec::new(),
            sourcemap: None,
        };

        let text = render(&outcome);
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("error[WLS004 yaml-parse]: Invalid YAML"));
        assert_eq!(
            lines.next().map(str::trim_start),
            Some("Unexpected token in frontmatter"),
        );
        assert_eq!(lines.next(), Some("  --> .claude/agents/example.md:4"));
        assert_eq!(lines.next(), Some("  help: Fix the YAML frontmatter."));
    }
}
