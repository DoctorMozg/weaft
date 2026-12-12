//! Ordered writer types for the version 1 JSON contract.

use serde::Serialize;

use crate::finding::{Finding, Severity, Source};
use crate::run::Outcome;
use crate::sourcemap;

/// Version shared by successful and fatal JSON documents.
const VERSION: u8 = 1;

/// Field declaration order matches the v1 wire order.
#[derive(Serialize)]
struct Scan<'a> {
    version: u8,
    findings: Vec<JsonFinding<'a>>,
    files_checked: Vec<CheckedFile<'a>>,
    skipped: Vec<SkippedFile<'a>>,
    summary: Summary<'a>,
}

/// Findings carry the final effective severity and only known metadata.
#[derive(Serialize)]
struct JsonFinding<'a> {
    rule: &'static str,
    name: &'static str,
    severity: &'static str,
    path: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<usize>,
    message: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    help: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    host: Option<&'static str>,
    #[serde(skip_serializing_if = "<[Source]>::is_empty")]
    sources: &'a [Source],
}

impl<'a> From<&'a Finding> for JsonFinding<'a> {
    fn from(finding: &'a Finding) -> Self {
        Self {
            rule: finding.rule().code(),
            name: finding.rule().name(),
            severity: finding.severity.as_str(),
            path: &finding.path,
            line: finding.line,
            column: finding.column,
            message: &finding.message,
            help: finding.help.as_deref(),
            host: finding.host,
            sources: &finding.sources,
        }
    }
}

/// Inventory entry for a file checked during the scan.
#[derive(Serialize)]
struct CheckedFile<'a> {
    path: &'a str,
    kind: &'static str,
}

/// Inventory entry for an input the scan skipped.
#[derive(Serialize)]
struct SkippedFile<'a> {
    path: &'a str,
    reason: &'static str,
}

/// Finding counts after severity overrides and strict escalation.
#[derive(Serialize)]
struct Summary<'a> {
    errors: usize,
    warnings: usize,
    #[serde(flatten)]
    sourcemap: Option<&'a sourcemap::Summary>,
}

/// A tool failure has its own v1 document shape.
#[derive(Serialize)]
struct Failure<'a> {
    version: u8,
    error: ErrorMessage<'a>,
}

/// Fatal diagnostic payload.
#[derive(Serialize)]
struct ErrorMessage<'a> {
    message: &'a str,
}

/// Render the outcome in the order established by the lint pipeline.
pub fn render(outcome: &Outcome) -> String {
    let errors = outcome
        .findings
        .iter()
        .filter(|finding| finding.severity == Severity::Error)
        .count();
    let scan = Scan {
        version: VERSION,
        findings: outcome.findings.iter().map(JsonFinding::from).collect(),
        files_checked: outcome
            .files_checked
            .iter()
            .map(|(path, kind)| CheckedFile {
                path,
                kind: kind.as_str(),
            })
            .collect(),
        skipped: outcome
            .skipped
            .iter()
            .map(|(path, reason)| SkippedFile { path, reason })
            .collect(),
        summary: Summary {
            errors,
            warnings: outcome.findings.len() - errors,
            sourcemap: outcome.sourcemap.as_ref(),
        },
    };
    document(&scan)
}

/// Render the sole stdout document for a failed invocation.
pub fn render_error(message: &str) -> String {
    document(&Failure {
        version: VERSION,
        error: ErrorMessage { message },
    })
}

/// End each complete document with one newline for terminal and pipeline use.
fn document(value: &impl Serialize) -> String {
    let mut json = serde_json::to_string(value).expect("v1 output contains only JSON types");
    json.push('\n');
    json
}
