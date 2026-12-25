use super::*;

fn decode(src: &str) -> JsonValue {
    decode_json(src).unwrap_or_else(|e| panic!("decode failed: {e:?}"))
}

fn num(text: &str) -> JsonValue {
    JsonValue::Number(text.to_owned())
}

#[test]
fn decode_keeps_member_order_and_value_types() {
    let v = decode(r#"{"z": 1, "a": [true, null, "s"], "m": {"y": false, "b": 2}}"#);
    assert_eq!(
        v,
        JsonValue::Object(vec![
            ("z".into(), num("1")),
            (
                "a".into(),
                JsonValue::Array(vec![
                    JsonValue::Bool(true),
                    JsonValue::Null,
                    JsonValue::String("s".into()),
                ])
            ),
            (
                "m".into(),
                JsonValue::Object(vec![
                    ("y".into(), JsonValue::Bool(false)),
                    ("b".into(), num("2")),
                ])
            ),
        ])
    );
    assert_eq!(
        v.get("a"),
        Some(&JsonValue::Array(vec![
            JsonValue::Bool(true),
            JsonValue::Null,
            JsonValue::String("s".into()),
        ]))
    );
    assert_eq!(v.get("missing"), None);
    assert_eq!(JsonValue::Array(vec![]).get("z"), None);
}

#[test]
fn decode_rejects_duplicate_members_at_every_depth() {
    let cases = [
        (r#"{"hooks": {}, "hooks": {}}"#, "", "hooks"),
        (r#"{"hooks": {"Stop": [], "Stop": []}}"#, "/hooks", "Stop"),
        (
            r#"{"hooks": {"Stop": [{"matcher": "a", "matcher": "b", "hooks": []}]}}"#,
            "/hooks/Stop/0",
            "matcher",
        ),
        (
            r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "type": "http"}]}]}}"#,
            "/hooks/Stop/0/hooks/0",
            "type",
        ),
        (
            r#"{"a": [{"input": {"dupe": 1, "dupe": 2}}]}"#,
            "/a/0/input",
            "dupe",
        ),
    ];
    for (src, pointer, key) in cases {
        let err = decode_json(src).expect_err(src);
        assert_eq!(err.pointer, pointer, "{src}");
        assert!(err.message.contains(key), "{src}: {}", err.message);
    }
}

#[test]
fn pointer_escapes_tilde_and_slash_in_member_names() {
    let err = decode_json(r#"{"a/b": {"c~d": {"x": 1, "x": 2}}}"#).unwrap_err();
    assert_eq!(err.pointer, "/a~1b/c~0d");
}

#[test]
fn decode_rejects_malformed_text() {
    for src in [
        "",
        "{",
        r#"{"a": }"#,
        "{} trailing",
        r#"{"a": 1,}"#,
        "[1 2]",
    ] {
        assert!(decode_json(src).is_err(), "{src:?} must fail");
    }
}

#[test]
fn escape_before_a_multibyte_char_is_an_error_not_a_panic() {
    for src in ["{\"s\": \"\\\u{e9}\"}", "{\"s\": \"a\\\u{1F600}b\"}"] {
        let err = decode_json(src).expect_err(src);
        assert_eq!(err.pointer, "/s", "{src}");
        assert!(
            err.message.contains("invalid string escape"),
            "{src}: {}",
            err.message
        );
    }
}

#[test]
fn numbers_keep_their_literal_text_through_encode() {
    let v = decode(r#"{"a": 10, "b": 1.50, "c": -0, "d": 1e3, "e": 12345678901234567890}"#);
    assert_eq!(v.get("b"), Some(&num("1.50")));
    assert_eq!(v.get("d"), Some(&num("1e3")));
    assert_eq!(
        encode_json(&v),
        "{\n  \"a\": 10,\n  \"b\": 1.50,\n  \"c\": -0,\n  \"d\": 1e3,\n  \"e\": 12345678901234567890\n}\n"
    );
}

#[test]
fn strings_decode_escapes_and_encode_like_serde_json() {
    let v = decode(r#"{"s": "q\"b\\n\n\t\u00e9\/\u0001"}"#);
    assert_eq!(
        v.get("s"),
        Some(&JsonValue::String("q\"b\\n\n\t\u{e9}/\u{1}".into()))
    );
    let expected = serde_json::to_string_pretty(&serde_json::json!({
        "s": "q\"b\\n\n\t\u{e9}/\u{1}"
    }))
    .unwrap()
        + "\n";
    assert_eq!(encode_json(&v), expected);
}

#[test]
fn surrogate_pair_escape_decodes_and_encodes_like_serde_json() {
    let v = decode(r#"{"s": "smile \ud83d\ude00"}"#);
    assert_eq!(
        v.get("s"),
        Some(&JsonValue::String("smile \u{1F600}".into()))
    );
    let expected =
        serde_json::to_string_pretty(&serde_json::json!({"s": "smile \u{1F600}"})).unwrap() + "\n";
    assert_eq!(encode_json(&v), expected);
}

#[test]
fn number_with_leading_zero_is_rejected() {
    for src in [r#"{"a": 01}"#, "[-01]", r#"{"timeout": 007}"#] {
        assert!(serde_json::from_str::<serde_json::Value>(src).is_err());
        assert!(decode_json(src).is_err(), "{src:?} must fail");
    }
    assert_eq!(
        decode("[0, -0.5]"),
        JsonValue::Array(vec![num("0"), num("-0.5")])
    );
}

#[test]
fn encode_is_two_space_pretty_in_stored_order_with_trailing_newline() {
    let v = JsonValue::Object(vec![
        ("z".into(), JsonValue::Bool(true)),
        (
            "a".into(),
            JsonValue::Array(vec![
                num("1"),
                JsonValue::Object(vec![("k".into(), JsonValue::Null)]),
            ]),
        ),
        (
            "s".into(),
            JsonValue::String("${CLAUDE_PLUGIN_ROOT} {{ x }}".into()),
        ),
    ]);
    assert_eq!(
        encode_json(&v),
        "{\n  \"z\": true,\n  \"a\": [\n    1,\n    {\n      \"k\": null\n    }\n  ],\n  \"s\": \"${CLAUDE_PLUGIN_ROOT} {{ x }}\"\n}\n"
    );
}

#[test]
fn port_fixtures_round_trip_byte_for_byte() {
    for src in [
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/structured_hooks/mz-memory.json"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/structured_hooks/mz-knowledge.json"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/structured_hooks/mz-handoff.json"
        )),
    ] {
        assert_eq!(encode_json(&decode(src)), src);
    }
}
