use std::path::PathBuf;

use super::{KeyRow, KeyStatus, WLC009, check_key};
use crate::context::CheckedFile;
use crate::discovery::FileKind;
use crate::finding::Severity;
use crate::frontmatter::parse;

#[test]
fn synthetic_rejected_row_reports_the_documented_failure() {
    let contents = "---\nname: reviewer\nsynthetic-key: true\n---\nReview the change.\n";
    let path = ".claude/agents/reviewer.md";
    let file = CheckedFile {
        rel: path.into(),
        abs: PathBuf::from(path),
        kind: FileKind::ClaudeSubagent,
        reported_kind: FileKind::ClaudeSubagent,
        entry: None,
        contents: contents.into(),
        frontmatter: parse(contents),
    };
    let row = KeyRow {
        host: "synthetic-host",
        kind: FileKind::ClaudeSubagent,
        key: "synthetic-key",
        status: KeyStatus::Rejected("The synthetic loader refuses to load this file."),
        restricts: false,
        source: "https://example.invalid/synthetic-loader",
        checked_on: "2026-12-12",
    };
    let frontmatter = file.frontmatter.as_ref().expect("synthetic frontmatter");
    let value = &frontmatter.mapping.as_ref().expect("synthetic mapping")[row.key];
    let finding = check_key(&file, frontmatter, row.key, value, &row)
        .expect("synthetic rejected key should report a finding");

    assert_eq!(finding.rule(), &WLC009);
    assert_eq!(finding.severity, Severity::Error);
    assert_eq!(finding.path, path);
    assert_eq!(finding.host, Some(row.host));
    assert_eq!(finding.line, Some(3));
    assert_eq!(finding.column, None);
    assert_eq!(
        finding.message,
        "`synthetic-host` rejects `synthetic-key`. The synthetic loader refuses to load this file."
    );
    assert!(finding.help.expect("source help").contains(row.source));
}
