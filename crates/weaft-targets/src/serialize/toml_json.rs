//! TOML (body-as-field) and JSON framing.
//!
//! TOML carries the rendered body in a designated body-carrier field (the codex subagent
//! `developer_instructions`); JSON serializes the mapped fields / singleton value as the
//! whole document (claude `settings.json`, `.mcp.json`).
//!
//! Both formats are deterministic: `toml::Table` and `serde_json::Map` are `BTreeMap`-backed
//! here (neither crate's `preserve_order` feature is enabled), so a given field set always
//! serializes to identical bytes.

use crate::serialize::Serializer;
use yaml_serde::Value;

/// The codex subagent body-carrier field: a TOML document has no trailing prose block, so the
/// rendered body rides in this field (ADR-0002 / the codex `.toml` subagent dialect).
const TOML_BODY_CARRIER: &str = "developer_instructions";

/// `Toml` framing: serialize the ordered fields to a TOML table, carrying the rendered body in
/// the `TOML_BODY_CARRIER` field.
///
/// If the field-map already supplied `developer_instructions` (the `map`-stage transform hook
/// does this for the codex subagent cell), that value wins and the `body` argument is redundant;
/// otherwise a non-empty `body` is injected under the carrier key so the body always reaches the
/// document.
pub struct TomlDocument;

impl Serializer for TomlDocument {
    fn frame(&self, fields: &[(String, Value)], body: &str) -> String {
        let mut table = toml::value::Table::new();
        for (key, value) in fields {
            if let Some(toml_value) = yaml_to_toml(value) {
                table.insert(key.clone(), toml_value);
            }
        }
        if !body.is_empty() && !table.contains_key(TOML_BODY_CARRIER) {
            table.insert(
                TOML_BODY_CARRIER.to_string(),
                toml::Value::String(body.to_string()),
            );
        }
        // A `toml::Table` serializes infallibly here: every value originates from a YAML scalar /
        // sequence / mapping converted to a representable TOML value, so there are no non-string
        // map keys or other unencodable shapes. Fall back to empty rather than panicking.
        toml::to_string(&table).unwrap_or_default()
    }
}

/// `Json` framing: serialize the ordered fields as a JSON object document.
///
/// For settings / `.mcp.json` singletons the fields *are* the whole document, so the `body`
/// argument is ignored. Output uses `serde_json`'s pretty printer; the `BTreeMap`-backed object
/// keeps key order stable across runs.
pub struct JsonDocument;

impl Serializer for JsonDocument {
    fn frame(&self, fields: &[(String, Value)], _body: &str) -> String {
        let mut object = serde_json::Map::new();
        for (key, value) in fields {
            object.insert(key.clone(), yaml_to_json(value));
        }
        // Pretty-printing a plain `serde_json::Value::Object` is infallible (no custom Serialize
        // that can error); fall back to an empty object on the impossible error branch.
        serde_json::to_string_pretty(&serde_json::Value::Object(object))
            .unwrap_or_else(|_| "{}".to_string())
    }
}

/// Convert a `yaml_serde::Value` to a `toml::Value`.
///
/// TOML has no null, so `Null` (and any unrepresentable shape) yields `None` and the caller
/// omits the key — matching the v1 frontmatter rule of dropping absent fields. `Tagged` values
/// are unwrapped to their inner value (weaft never authors YAML tags).
fn yaml_to_toml(value: &Value) -> Option<toml::Value> {
    match value {
        Value::Null => None,
        Value::Bool(b) => Some(toml::Value::Boolean(*b)),
        Value::Number(n) => yaml_number_to_toml(n),
        Value::String(text) => Some(toml::Value::String(text.clone())),
        Value::Sequence(items) => Some(toml::Value::Array(
            items.iter().filter_map(yaml_to_toml).collect(),
        )),
        Value::Mapping(map) => {
            let mut table = toml::value::Table::new();
            for (k, v) in map {
                // TOML keys are strings; skip any non-string key rather than fail the whole doc.
                if let (Some(key), Some(val)) = (k.as_str(), yaml_to_toml(v)) {
                    table.insert(key.to_string(), val);
                }
            }
            Some(toml::Value::Table(table))
        },
        Value::Tagged(tagged) => yaml_to_toml(&tagged.value),
    }
}

/// Convert a `yaml_serde::Value` to a `serde_json::Value`.
///
/// JSON has a null, so `Null` maps to `serde_json::Value::Null`. Non-finite floats (which JSON
/// cannot represent) fall back to `Null`. `Tagged` values are unwrapped to their inner value.
pub(crate) fn yaml_to_json(value: &Value) -> serde_json::Value {
    match value {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Number(n) => yaml_number_to_json(n),
        Value::String(text) => serde_json::Value::String(text.clone()),
        Value::Sequence(items) => {
            serde_json::Value::Array(items.iter().map(yaml_to_json).collect())
        },
        Value::Mapping(map) => {
            let mut object = serde_json::Map::new();
            for (k, v) in map {
                if let Some(key) = k.as_str() {
                    object.insert(key.to_string(), yaml_to_json(v));
                }
            }
            serde_json::Value::Object(object)
        },
        Value::Tagged(tagged) => yaml_to_json(&tagged.value),
    }
}

/// Map a YAML number to a TOML number, preserving the integer/float distinction.
///
/// A `u64` above `i64::MAX` has no lossless TOML representation (TOML integers are `i64`), so it
/// yields `None` and the key is dropped rather than silently truncated.
fn yaml_number_to_toml(number: &yaml_serde::Number) -> Option<toml::Value> {
    if let Some(i) = number.as_i64() {
        return Some(toml::Value::Integer(i));
    }
    number.as_f64().map(toml::Value::Float)
}

/// Map a YAML number to a JSON number, preserving the integer/float distinction. Non-finite
/// floats are not representable in JSON and fall back to `Null`.
fn yaml_number_to_json(number: &yaml_serde::Number) -> serde_json::Value {
    if let Some(i) = number.as_i64() {
        serde_json::Value::Number(i.into())
    } else if let Some(u) = number.as_u64() {
        serde_json::Value::Number(u.into())
    } else if let Some(f) = number.as_f64() {
        serde_json::Number::from_f64(f).map_or(serde_json::Value::Null, serde_json::Value::Number)
    } else {
        serde_json::Value::Null
    }
}

#[cfg(test)]
#[path = "toml_json_tests.rs"]
mod tests;
