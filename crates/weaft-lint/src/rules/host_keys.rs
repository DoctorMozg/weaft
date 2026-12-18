//! Find native frontmatter keys that selected hosts ignore or reject.

use yaml_serde::{Mapping, Value};

use crate::context::{CheckedFile, Context};
use crate::discovery::FileKind;
use crate::finding::{Finding, Severity};
use crate::frontmatter::Frontmatter;
use crate::hosts::rules::{WLC008, WLC009};
use crate::spec::{Basis, Example, RuleSpec};

use super::tables::keys::{CHECKED_ON, CURSOR_RULES, IgnoreReason, KEYS, KeyRow, KeyStatus};

const IGNORED: RuleSpec = RuleSpec {
    rule: &WLC008,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "A selected host ignores a frontmatter key, or its documentation omits support for the `tools` key on Cursor agents. Cursor ignores `globs` and `description` when `alwaysApply: true`. Claude Code's general handling of unknown subagent fields supports a warning for `readonly`. [Cursor agent fields](https://docs.grok.com/build/agents-window/subagents#configuration-fields), [Claude Code agent fields](https://code.claude.com/docs/en/sub-agents#frontmatter-reference).",
    hosts: &["claude-code", "cursor"],
    source: CURSOR_RULES,
    checked_on: CHECKED_ON,
    counterparts: &[],
    pass: Example {
        files: &[(
            ".cursor/rules/review.mdc",
            "---\nalwaysApply: false\nglobs: src/**/*.rs\n---\nReview Rust changes.\n",
        )],
        config: "",
    },
    fail: Example {
        files: &[(
            ".cursor/rules/review.mdc",
            "---\nalwaysApply: true\nglobs: src/**/*.rs\n---\nReview Rust changes.\n",
        )],
        config: "",
    },
};

pub const SPECS: &[RuleSpec] = &[IGNORED];

/// Check only parseable mappings on files a selected host reads.
pub fn check(ctx: &Context, out: &mut Vec<Finding>) {
    for file in &ctx.files {
        let Some(frontmatter) = file
            .frontmatter
            .as_ref()
            .filter(|block| block.error.is_none())
        else {
            continue;
        };
        let Some(mapping) = frontmatter.mapping.as_ref() else {
            continue;
        };
        let cursor_package = ctx.discovery.is_native_cursor_package_agent(&file.rel);
        if cursor_package && (ctx.hosts.contains("cursor") || ctx.config.hosts.is_none()) {
            check_keys(
                ("cursor", FileKind::CursorAgent),
                file,
                frontmatter,
                mapping,
                out,
            );
        }
        for &host in &ctx.hosts {
            let alternate = match host {
                "claude-code" => ctx.discovery.native_alternate_kind(host, file),
                "cursor" if cursor_package => continue,
                _ => None,
            };
            if let Some(kind) =
                alternate.or_else(|| ctx.host_reads(host, file).then_some(file.kind))
            {
                check_keys((host, kind), file, frontmatter, mapping, out);
            }
        }
    }
}

/// Explicit key rows precede the documented wildcard for their native format.
fn check_keys(
    (host, kind): (&str, FileKind),
    file: &CheckedFile,
    frontmatter: &Frontmatter,
    mapping: &Mapping,
    out: &mut Vec<Finding>,
) {
    for (key, value) in mapping {
        let Some(key) = key.as_str() else {
            continue;
        };
        let row = KEYS
            .iter()
            .find(|row| row.host == host && row.kind == kind && (row.key == key || row.key == "*"));
        if let Some(finding) = row.and_then(|row| check_key(file, frontmatter, key, value, row)) {
            out.push(finding);
        }
    }
}

/// Apply the read-side status and attach the source and key location.
fn check_key(
    file: &CheckedFile,
    frontmatter: &Frontmatter,
    key: &str,
    value: &Value,
    row: &KeyRow,
) -> Option<Finding> {
    let (rule, severity, message, help) = match row.status {
        KeyStatus::Accepted => return None,
        KeyStatus::Rejected(failure) => (
            &WLC009,
            Severity::Error,
            format!("`{}` rejects `{key}`. {failure}", row.host),
            "Hard requirement. Remove the rejected key before using this file.",
        ),
        KeyStatus::Ignored(IgnoreReason::Undocumented) => (
            IGNORED.rule,
            IGNORED.default,
            format!("`{}` does not document support for `{key}`", row.host),
            "Recommendation. Verify which settings this host uses to restrict tools.",
        ),
        KeyStatus::Ignored(IgnoreReason::AlwaysApply) => {
            let always_apply = frontmatter
                .mapping
                .as_ref()?
                .get("alwaysApply")?
                .as_bool()?;
            if !always_apply {
                return None;
            }
            (
                IGNORED.rule,
                IGNORED.default,
                format!("`{}` ignores `{key}` when `alwaysApply: true`", row.host),
                "Recommendation. Remove the unused key or change when the rule applies.",
            )
        },
        KeyStatus::Ignored(IgnoreReason::Documented) => {
            let help = if row.restricts && restricts(key, value) {
                "Recommendation. Use a supported restriction to limit the agent."
            } else {
                "Recommendation. Remove the ignored key or use one the host supports."
            };
            (
                IGNORED.rule,
                IGNORED.default,
                format!("`{}` ignores `{key}`", row.host),
                help,
            )
        },
    };
    Some(
        Finding::new(rule, severity, &file.rel, message)
            .at(frontmatter.key_line(key), None)
            .with_field(key)
            .with_help(format!(
                "{help} Source: {} (checked {}).",
                row.source, row.checked_on
            ))
            .for_host(row.host),
    )
}

/// An inert setting cannot widen permissions when it is ignored.
fn restricts(key: &str, value: &Value) -> bool {
    match key {
        "readonly" => value.as_bool() == Some(true),
        "tools" => {
            value.as_sequence().is_some_and(|items| !items.is_empty())
                || value.as_str().is_some_and(|text| !text.trim().is_empty())
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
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
}
