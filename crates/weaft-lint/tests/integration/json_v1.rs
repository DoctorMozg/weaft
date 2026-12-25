//! Independent consumer for the frozen v1 JSON contract.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::Project;

use serde::{Deserialize, Deserializer};

/// The two allowed top-level documents are mutually exclusive.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Document {
    Scan(Scan),
    Failure(ToolFailure),
}

/// Completed scan, including runs that report lint errors.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Scan {
    version: u32,
    findings: Vec<Finding>,
    files_checked: Vec<CheckedFile>,
    skipped: Vec<SkippedFile>,
    summary: Summary,
}

/// Consumer identity is keyed on `rule`. The `name` is for display only.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Finding {
    rule: String,
    name: String,
    severity: Severity,
    path: String,
    #[serde(default, deserialize_with = "present")]
    line: Option<usize>,
    #[serde(default, deserialize_with = "present")]
    column: Option<usize>,
    message: String,
    #[serde(default, deserialize_with = "present")]
    help: Option<String>,
    #[serde(default, deserialize_with = "present")]
    host: Option<String>,
    #[serde(default, deserialize_with = "present")]
    sources: Option<Vec<Origin>>,
}

/// A source is identified by its artifact and weaft-project-relative path.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Origin {
    artifact: String,
    source_path: String,
}

/// Optional fields may be omitted but must hold their declared type when present.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// Severity labels published by v1.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Severity {
    Warning,
    Error,
}

/// Paths included in the scan and their discovered kinds.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct CheckedFile {
    path: String,
    kind: String,
}

/// Inventory entry skipped during an emitted-mode scan.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct SkippedFile {
    path: String,
    reason: String,
}

/// Totals use the final severities.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Summary {
    errors: usize,
    warnings: usize,
    #[serde(default, deserialize_with = "present")]
    sourcemap: Option<String>,
    #[serde(default, deserialize_with = "present")]
    sourcemap_stale: Option<usize>,
}

/// Fatal invocation result.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolFailure {
    version: u32,
    error: ErrorMessage,
}

/// Fatal error payload.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ErrorMessage {
    message: String,
}

/// Read exactly one scan result.
fn scan(bytes: &[u8]) -> Scan {
    match serde_json::from_slice::<Document>(bytes).expect("one v1 document") {
        Document::Scan(scan) => {
            assert_eq!(scan.version, 1);
            assert!(scan.skipped.is_empty());
            scan
        },
        Document::Failure(failure) => panic!("expected scan result, got {failure:?}"),
    }
}

/// Read exactly one tool error.
fn failure(bytes: &[u8]) -> ToolFailure {
    match serde_json::from_slice::<Document>(bytes).expect("one v1 document") {
        Document::Failure(failure) => {
            assert_eq!(failure.version, 1);
            failure
        },
        Document::Scan(scan) => panic!("expected tool error, got {scan:?}"),
    }
}

#[test]
fn reads_hand_written_contract_examples() {
    let clean = scan(include_bytes!("../fixtures/json-v1/clean.json"));
    assert!(clean.findings.is_empty());
    assert_eq!(clean.files_checked[0].path, "AGENTS.md");
    assert_eq!(
        clean.summary,
        Summary {
            errors: 0,
            warnings: 0,
            sourcemap: None,
            sourcemap_stale: None,
        }
    );

    let findings = scan(include_bytes!("../fixtures/json-v1/findings.json"));
    assert_findings(&findings);

    let fatal = failure(include_bytes!("../fixtures/json-v1/tool-error.json"));
    assert_eq!(fatal.error.message, "Cannot inspect the requested input.");
}

#[test]
fn rejects_null_optional_fields_and_unknown_keys() {
    let valid = include_str!("../fixtures/json-v1/findings.json");
    serde_json::from_str::<Document>(valid).unwrap();
    for inserted in ["\"line\": null, ", "\"unknown\": true, "] {
        let invalid = valid.replacen(
            "\"rule\": \"WLF003\"",
            &format!("{inserted}\"rule\": \"WLF003\""),
            1,
        );
        assert_ne!(valid, invalid, "{inserted}");
        assert!(
            serde_json::from_str::<Document>(&invalid).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn reads_the_json_snapshot_with_the_same_consumer() {
    let file = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/integration/snapshots/integration__formats__json_v1.snap"
    ));
    let crlf = file.replace("\r\n", "\n").replace('\n', "\r\n");
    for snapshot in [file, &crlf] {
        let result = scan(snapshot_body(snapshot).as_bytes());
        assert_findings(&result);
        assert!(
            result.findings[0]
                .message
                .contains("percent%: comma,\nnext\rline")
        );
    }
}

/// Skip the insta metadata without changing the JSON bytes.
fn snapshot_body(file: &str) -> &str {
    let (opening, mut header) = file.split_once('\n').expect("insta snapshot header");
    assert_eq!(opening.trim_end_matches('\r'), "---");
    loop {
        let (line, rest) = header.split_once('\n').expect("insta snapshot body");
        if line.trim_end_matches('\r') == "---" {
            return rest;
        }
        header = rest;
    }
}

/// Both known findings are sorted by path, with their optional data intact.
fn assert_findings(scan: &Scan) {
    let [located, notice] = scan.findings.as_slice() else {
        panic!("expected two findings, got {:?}", scan.findings);
    };
    assert_eq!(located.rule, "WLS004");
    assert_eq!(located.name, "yaml-parse");
    assert_eq!(located.severity, Severity::Error);
    assert_eq!(located.path, ".claude/agents/example.md");
    assert_eq!((located.line, located.column), (Some(3), Some(6)));
    assert!(located.message.starts_with("Invalid YAML frontmatter"));
    assert!(
        located
            .help
            .as_deref()
            .unwrap()
            .contains("Fix the YAML frontmatter.")
    );
    assert_eq!(located.host.as_deref(), Some("claude-code"));
    assert!(located.sources.is_none());
    assert_eq!(notice.rule, "WLF003");
    assert_eq!(notice.name, "config-notice");
    assert_eq!(notice.severity, Severity::Warning);
    assert_eq!(notice.path, "weaft-lint.toml");
    assert_eq!(
        (notice.line, notice.column, &notice.help, &notice.host),
        (None, None, &None, &None)
    );
    assert!(notice.message.contains("ignored"));
    assert!(notice.sources.is_none());

    assert_eq!(
        scan.files_checked,
        [CheckedFile {
            path: located.path.clone(),
            kind: "claude-subagent".into(),
        }]
    );
    assert_eq!(
        scan.summary,
        Summary {
            errors: 1,
            warnings: 1,
            sourcemap: None,
            sourcemap_stale: None,
        }
    );
}

#[test]
fn binary_clean_scan_returns_an_empty_findings_list() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "# Project instructions\n");

    let output = tree.cmd().args(["--format", "json"]).assert().success();
    let result = scan(&output.get_output().stdout);
    let expected = scan(include_bytes!("../fixtures/json-v1/clean.json"));
    assert!(result.findings.is_empty());
    assert_eq!(result.files_checked, expected.files_checked);
    assert_eq!(result.summary, expected.summary);
}

#[test]
fn binary_reports_sorted_findings_with_and_without_coordinates() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(".weaft-lint.toml", "ignored configuration");
    tree.file(
        ".claude/agents/example.md",
        "---\nname: example\nbad: @\n---\n",
    );

    let output = tree.cmd().args(["--format", "json"]).assert().code(1);
    assert_findings(&scan(&output.get_output().stdout));
}

#[test]
fn binary_sorts_config_notices_between_file_findings() {
    let before = ".claude/agents/before.md";
    let after = "z/.claude/agents/after.md";
    let invalid = "---\nname: example\nbad: @\n---\n";
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(before, invalid);
    tree.file(after, invalid);
    tree.file(".weaft-lint.toml", "ignored configuration");

    let output = tree.cmd().args(["--format", "json"]).assert().code(1);
    let result = scan(&output.get_output().stdout);
    assert_eq!(
        result
            .findings
            .iter()
            .map(|finding| (finding.path.as_str(), finding.rule.as_str(), finding.line))
            .collect::<Vec<_>>(),
        [
            (before, "WLS004", Some(3)),
            ("weaft-lint.toml", "WLF003", None),
            (after, "WLS004", Some(3)),
        ]
    );
}

#[test]
fn binary_json_uses_the_final_severity_and_totals_under_strict() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(
        ".claude/skills/example/SKILL.md",
        "---\nname: example\nbad: @\n---\n",
    );

    for (args, severity, code, summary) in [
        (
            &[][..],
            Severity::Warning,
            0,
            Summary {
                errors: 0,
                warnings: 1,
                sourcemap: None,
                sourcemap_stale: None,
            },
        ),
        (
            &["--strict"][..],
            Severity::Error,
            1,
            Summary {
                errors: 1,
                warnings: 0,
                sourcemap: None,
                sourcemap_stale: None,
            },
        ),
    ] {
        let output = tree
            .cmd()
            .args(["--format", "json"])
            .args(args)
            .assert()
            .code(code);
        let result = scan(&output.get_output().stdout);
        let [finding] = result.findings.as_slice() else {
            panic!("expected one YAML finding, got {:?}", result.findings);
        };
        assert_eq!(finding.rule, "WLS004");
        assert_eq!(finding.severity, severity);
        assert_eq!(result.summary, summary);
    }
}

#[test]
fn binary_tool_errors_are_one_document_even_after_a_config_notice() {
    let tree = Project::new();
    tree.git_dir(".");

    for has_notice in [false, true] {
        if has_notice {
            tree.file(".weaft-lint.toml", "ignored configuration");
        }
        let output = tree.cmd().args(["--format", "json"]).assert().code(2);
        let result = failure(&output.get_output().stdout);
        assert!(result.error.message.contains("no files found"));
        assert!(!result.error.message.contains(".weaft-lint.toml"));
        let stdout = std::str::from_utf8(&output.get_output().stdout).unwrap();
        let version_key = stdout.find("\"version\"").unwrap();
        let error_key = stdout.find("\"error\"").unwrap();
        let message_key = stdout.find("\"message\"").unwrap();
        assert!(version_key < error_key && error_key < message_key);
    }
}

#[test]
fn emitted_binary_matches_strict_v1_example_and_snapshot() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(
        "weaft-lint.toml",
        "version = 1\n[codex]\nproject_doc_max_bytes = 4096\n",
    );
    tree.file(
        "out/codex/AGENTS.md",
        include_bytes!("../fixtures/emitted-sourcemap/codex/AGENTS.md"),
    );
    tree.file(
        "out/codex/.agents/skills/s/SKILL.md",
        include_bytes!("../fixtures/emitted-sourcemap/codex/.agents/skills/s/SKILL.md"),
    );
    let map_path = "out/.weaft/codex.sourcemap.json";
    tree.file(
        map_path,
        include_bytes!("../fixtures/emitted-sourcemap/.weaft/codex.sourcemap.json"),
    );

    let output = tree
        .cmd()
        .args([
            "--format",
            "json",
            "--emitted",
            "codex",
            "out/codex",
            "--sourcemap",
            map_path,
        ])
        .assert()
        .code(1);
    let stdout = &output.get_output().stdout;
    let expected = scan(include_bytes!("../fixtures/json-v1/emitted-sourcemap.json"));
    assert_eq!(scan(stdout), expected);

    let snapshot = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/integration/snapshots/integration__json_v1__emitted_sourcemap.snap"
    ));
    assert_eq!(scan(snapshot_body(snapshot).as_bytes()), expected);
    insta::assert_snapshot!("emitted_sourcemap", std::str::from_utf8(stdout).unwrap());
}

#[test]
fn emitted_contract_rejects_unknown_source_keys_and_null_fields() {
    let document = include_str!("../fixtures/json-v1/emitted-sourcemap.json");
    let mut null_sources: serde_json::Value = serde_json::from_str(document).unwrap();
    null_sources["findings"][0]["sources"] = serde_json::Value::Null;
    assert!(serde_json::from_value::<Document>(null_sources).is_err());

    for (field, invalid) in [
        (
            r#""artifact": "a""#,
            r#""artifact": "a", "kind": "instruction""#,
        ),
        (r#""sourcemap": "used""#, r#""sourcemap": null"#),
        (r#""sourcemap_stale": 0"#, r#""sourcemap_stale": null"#),
    ] {
        let changed = document.replacen(field, invalid, 1);
        assert_ne!(document, changed);
        assert!(
            serde_json::from_str::<Document>(&changed).is_err(),
            "{changed}"
        );
    }
}
