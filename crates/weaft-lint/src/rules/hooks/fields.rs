//! Field validators shared by the hook handler checks.

use crate::finding::Finding;
use crate::rules::hooks::HookFile;
use serde_json::{Map, Value};

impl HookFile<'_> {
    pub(super) fn required_string(
        &self,
        handler: &Map<String, Value>,
        key: &str,
        subject: &str,
        findings: &mut Vec<Finding>,
    ) {
        if handler
            .get(key)
            .and_then(Value::as_str)
            .is_none_or(|value| value.trim().is_empty())
        {
            self.schema(
                findings,
                subject,
                format!("expected a nonempty `{key}` string"),
            );
        }
    }

    pub(super) fn field_types(
        &self,
        values: &Map<String, Value>,
        subject: &str,
        findings: &mut Vec<Finding>,
        fields: &[FieldType],
    ) {
        for (key, valid, expected) in fields {
            if values.get(*key).is_some_and(|value| !valid(value)) {
                self.schema(
                    findings,
                    subject,
                    format!("expected `{key}` to be {expected}"),
                );
            }
        }
    }
}

pub(super) type FieldType = (&'static str, fn(&Value) -> bool, &'static str);

pub(super) fn string_map(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|values| values.values().all(Value::is_string))
}

pub(super) fn string_array(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|values| values.iter().all(Value::is_string))
}

pub(super) fn nonnegative_or_null(value: &Value) -> bool {
    value.is_null() || value.is_u64()
}
