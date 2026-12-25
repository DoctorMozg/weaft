//! Cursor hook handlers.

use crate::finding::Finding;
use crate::rules::hooks::HookFile;
use crate::rules::hooks::schema::nonnegative_or_null;
use serde_json::{Map, Value};

impl HookFile<'_> {
    pub(crate) fn cursor_handler(
        &self,
        handler: &Map<String, Value>,
        kind: &str,
        subject: &str,
        findings: &mut Vec<Finding>,
    ) {
        self.field_types(
            handler,
            subject,
            findings,
            &[
                ("timeout", Value::is_number, "a number"),
                ("failClosed", Value::is_boolean, "a boolean"),
                (
                    "loop_limit",
                    nonnegative_or_null,
                    "a nonnegative integer or null",
                ),
            ],
        );
        match kind {
            "command" => {},
            "prompt" if self.plugin.is_none() => {
                self.required_string(handler, "prompt", subject, findings);
            },
            "prompt" => self.schema(
                findings,
                subject,
                "Cursor plugin hooks only support command handlers",
            ),
            _ => self.schema(
                findings,
                subject,
                format!("unrecognized handler type `{kind}`"),
            ),
        }
    }
}
