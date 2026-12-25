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
