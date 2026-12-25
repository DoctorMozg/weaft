//! Validation of hook matcher patterns.

use crate::finding::Finding;
use crate::rules::hooks::HookFile;
use regex_syntax::ast::{ErrorKind, parse::Parser};
use serde_json::{Map, Value};

impl HookFile<'_> {
    pub(super) fn matcher(
        &self,
        group: &Map<String, Value>,
        findings: &mut Vec<Finding>,
        subject: &str,
    ) {
        let Some(value) = group.get("matcher") else {
            return;
        };
        let Some(pattern) = value.as_str() else {
            self.schema(findings, subject, "expected `matcher` to be a string");
            return;
        };
        if invalid_matcher(pattern) {
            self.schema(findings, subject, format!("malformed matcher `{pattern}`"));
        }
    }
}

fn invalid_matcher(pattern: &str) -> bool {
    if matches!(pattern, "" | "*")
        || pattern.contains("(?")
        || pattern.contains("\\k")
        || unsupported_class_syntax(pattern)
        || pattern
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0] == b'\\' && pair[1].is_ascii_digit())
    {
        return false;
    }
    Parser::new().parse(pattern).is_err_and(|error| {
        matches!(
            error.kind(),
            ErrorKind::ClassUnclosed
                | ErrorKind::GroupUnclosed
                | ErrorKind::GroupUnopened
                | ErrorKind::EscapeUnexpectedEof
                | ErrorKind::RepetitionMissing
        )
    })
}

fn unsupported_class_syntax(pattern: &str) -> bool {
    let mut in_class = false;
    let mut chars = pattern.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\\' => {
                chars.next();
            },
            '[' if in_class || chars.peek() == Some(&']') => return true,
            '[' => {
                if chars.peek() == Some(&'^') {
                    chars.next();
                    if chars.peek() == Some(&']') {
                        return true;
                    }
                }
                in_class = true;
            },
            ']' => in_class = false,
            _ => {},
        }
    }
    false
}
