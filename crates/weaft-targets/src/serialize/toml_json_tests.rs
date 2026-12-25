use crate::serialize::frame;
use weaft_hosts::serfmt::SerFormat;
use yaml_serde::Value;

fn s(value: &str) -> Value {
    Value::String(value.to_string())
}

/// JSON framing ignores the body argument — for settings/mcp there is no separate body,
/// the document is the fields alone. A stray body must not leak into the JSON.
#[test]
fn json_framing_ignores_body_argument() {
    let fields = vec![("model".to_string(), s("claude-sonnet-4-5"))];
    let out = frame(SerFormat::Json, &fields, "STRAY BODY TEXT");

    assert_eq!(out, "{\n  \"model\": \"claude-sonnet-4-5\"\n}");
}

fn fields_from_yaml(source: &str) -> Vec<(String, Value)> {
    let mapping: yaml_serde::Mapping = yaml_serde::from_str(source).unwrap();
    mapping
        .into_iter()
        .map(|(k, v)| (k.as_str().unwrap().to_string(), v))
        .collect()
}

const MIXED_FIELDS: &str = "
flag: true
count: 42
neg: -7
ratio: 1.5
nothing: null
list: [1, a, null, [2]]
nested: {a: 1, b: {c: x, gone: null}}
tagged: !custom 5
";

#[test]
fn toml_frames_every_value_shape_and_drops_nulls() {
    let out = frame(SerFormat::Toml, &fields_from_yaml(MIXED_FIELDS), "");
    let expected = "count = 42
flag = true
list = [1, \"a\", [2]]
neg = -7
ratio = 1.5
tagged = 5

[nested]
a = 1

[nested.b]
c = \"x\"
";
    assert_eq!(out, expected);
}

#[test]
fn toml_drops_non_string_mapping_keys() {
    let out = frame(SerFormat::Toml, &fields_from_yaml("m: {1: a, k: b}"), "");
    assert_eq!(out, "[m]\nk = \"b\"\n");
}

#[test]
fn toml_injects_body_when_carrier_absent() {
    let out = frame(
        SerFormat::Toml,
        &fields_from_yaml("name: rev"),
        "Do it.\nTwice.",
    );
    assert_eq!(
        out,
        "developer_instructions = \"\"\"\nDo it.\nTwice.\"\"\"\nname = \"rev\"\n"
    );
}

#[test]
fn toml_keeps_existing_carrier_over_body() {
    let out = frame(
        SerFormat::Toml,
        &fields_from_yaml("developer_instructions: from field"),
        "from body",
    );
    assert_eq!(out, "developer_instructions = \"from field\"\n");
}

#[test]
fn toml_empty_body_injects_nothing() {
    let out = frame(SerFormat::Toml, &fields_from_yaml("name: rev"), "");
    assert_eq!(out, "name = \"rev\"\n");
}

#[test]
fn json_frames_every_value_shape() {
    let out = frame(SerFormat::Json, &fields_from_yaml(MIXED_FIELDS), "");
    let expected = r#"{
  "count": 42,
  "flag": true,
  "list": [
    1,
    "a",
    null,
    [
      2
    ]
  ],
  "neg": -7,
  "nested": {
    "a": 1,
    "b": {
      "c": "x",
      "gone": null
    }
  },
  "nothing": null,
  "ratio": 1.5,
  "tagged": 5
}"#;
    assert_eq!(out, expected);
}

#[test]
fn json_keeps_u64_above_i64_max_and_nulls_non_finite_floats() {
    let out = frame(
        SerFormat::Json,
        &fields_from_yaml("big: 18446744073709551615\ninf: .inf\nnan: .nan"),
        "",
    );
    assert_eq!(
        out,
        "{\n  \"big\": 18446744073709551615,\n  \"inf\": null,\n  \"nan\": null\n}"
    );
}

#[test]
fn json_drops_non_string_mapping_keys() {
    let out = frame(SerFormat::Json, &fields_from_yaml("m: {1: a, k: b}"), "");
    assert_eq!(out, "{\n  \"m\": {\n    \"k\": \"b\"\n  }\n}");
}

#[test]
fn json_empty_fields_is_empty_object() {
    assert_eq!(frame(SerFormat::Json, &[], ""), "{}");
}

#[test]
fn toml_drops_integers_above_i64_max() {
    let fields = fields_from_yaml("big: 9223372036854775808\nmax: 9223372036854775807");
    let out = frame(SerFormat::Toml, &fields, "");
    assert_eq!(out, "max = 9223372036854775807\n");
}
