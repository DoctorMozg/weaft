use crate::finding::{Finding, Severity};
use crate::hosts::rules::{WLF003, WLS004};

use super::{escalate_warnings, sort_findings};

#[test]
fn strict_leaves_non_escalating_config_notices_at_warning() {
    let mut findings = [
        Finding::new(&WLS004, Severity::Warning, "example.md", "invalid YAML"),
        Finding::new(
            &WLF003,
            Severity::Warning,
            "weaft-lint.toml",
            "config notice",
        ),
    ];

    escalate_warnings(&mut findings);

    assert!(matches!(findings[0].severity, Severity::Error));
    assert!(matches!(findings[1].severity, Severity::Warning));
}

#[test]
fn findings_sort_by_path_then_line_then_column_then_rule_code() {
    let finding = |rule, path, line, column| {
        let mut finding = Finding::new(rule, Severity::Warning, path, "warning");
        finding.line = Some(line);
        finding.column = Some(column);
        finding
    };
    let mut findings = [
        finding(&WLF003, "z.md", 1, 1),
        finding(&WLF003, "a.md", 8, 1),
        finding(&WLS004, "a.md", 7, 2),
        finding(&WLF003, "a.md", 7, 2),
        finding(&WLS004, "a.md", 7, 1),
    ];

    sort_findings(&mut findings);

    assert_eq!(
        findings.each_ref().map(|finding| (
            finding.path.as_str(),
            finding.line,
            finding.column,
            finding.rule().code(),
        )),
        [
            ("a.md", Some(7), Some(1), "WLS004"),
            ("a.md", Some(7), Some(2), "WLF003"),
            ("a.md", Some(7), Some(2), "WLS004"),
            ("a.md", Some(8), Some(1), "WLF003"),
            ("z.md", Some(1), Some(1), "WLF003"),
        ],
    );
}
