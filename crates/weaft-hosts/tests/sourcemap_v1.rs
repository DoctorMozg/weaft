#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};
use weaft_hosts::sourcemap::{
    SourceMap, SourceMapError, VERSION, fnv1a64, fnv1a64_hex, sidecar_path,
};

/// Hand-written example of the v1 wire contract.
const EXAMPLE: &str = include_str!("fixtures/sourcemap-v1.json");

/// Strict consumer shape for the frozen v1 sidecar.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct SidecarV1 {
    version: u32,
    files: Vec<FileV1>,
    omitted: Option<Vec<OmissionV1>>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct OmissionV1 {
    path: String,
    source_path: String,
    when: String,
}

/// Strict v1 file entry.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileV1 {
    path: String,
    fnv1a64: String,
    sources: Vec<SourceV1>,
}

/// Strict v1 source entry.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceV1 {
    artifact: String,
    kind: String,
    source_path: String,
}

#[test]
fn sourcemap_matches_the_v1_wire_contract() {
    let fixture: SidecarV1 = serde_json::from_str(EXAMPLE).unwrap();
    let map = SourceMap::from_json(EXAMPLE).unwrap();
    let output = map.to_json();

    assert_eq!(VERSION, 1);
    assert_eq!(fixture.version, VERSION);
    assert_eq!(fixture.files.len(), 2);
    let omitted = fixture.omitted.as_deref().unwrap();
    assert_eq!(
        omitted,
        [OmissionV1 {
            path: "skills/safe-deleter/references/extra.md".into(),
            source_path: "skills/safe-deleter/references/extra.md".into(),
            when: "params.extra".into(),
        }]
    );
    assert_eq!(fixture.files[0].sources.len(), 1);
    assert_eq!(fixture.files[1].sources.len(), 2);
    assert_eq!(serde_json::from_str::<SidecarV1>(&output).unwrap(), fixture);
    assert_eq!(output, EXAMPLE);
    assert_eq!(SourceMap::from_json(&output), Ok(map));
}

#[test]
fn sourcemap_matches_fnv1a64_vectors() {
    for (bytes, digest, hex) in [
        (b"".as_slice(), 0xcbf2_9ce4_8422_2325, "cbf29ce484222325"),
        (b"a".as_slice(), 0xaf63_dc4c_8601_ec8c, "af63dc4c8601ec8c"),
        (
            b"foobar".as_slice(),
            0x8594_4171_f739_67e8,
            "85944171f73967e8",
        ),
    ] {
        assert_eq!(fnv1a64(bytes), digest);
        assert_eq!(fnv1a64_hex(bytes), hex);
    }
}

#[test]
fn sourcemap_ignores_additive_fields_at_each_level() {
    let mut extended: Value = serde_json::from_str(EXAMPLE).unwrap();
    extended["metadata"] = json!({});
    extended["omitted"][0]["metadata"] = json!(true);
    for file in extended["files"].as_array_mut().unwrap() {
        file["metadata"] = json!(true);
        file["sources"][0]["metadata"] = json!(42);
    }

    assert_eq!(
        SourceMap::from_json(&extended.to_string()).unwrap(),
        SourceMap::from_json(EXAMPLE).unwrap()
    );
}

#[test]
fn sourcemap_reads_unknown_kinds_as_strings() {
    let mut extended: Value = serde_json::from_str(EXAMPLE).unwrap();
    extended["files"][0]["sources"][0]["kind"] = json!("future-kind");

    let map = SourceMap::from_json(&extended.to_string()).unwrap();
    assert_eq!(map.files[0].sources[0].kind, "future-kind");
}

#[test]
fn sourcemap_distinguishes_unsupported_versions_from_unreadable_input() {
    assert_eq!(
        SourceMap::from_json(r#"{"version":99,"files":[]}"#),
        Err(SourceMapError::UnsupportedVersion(99))
    );
    assert_eq!(
        SourceMap::from_json(r#"{"version":99,"entries":{}}"#),
        Err(SourceMapError::UnsupportedVersion(99))
    );
    assert_eq!(
        SourceMap::from_json(r#"{"version":0,"files":[]}"#),
        Err(SourceMapError::UnsupportedVersion(0))
    );
    for unreadable in [
        r#"{"version":99,"files":["#,
        r#"{"version":1,"files":[{}]}"#,
        "[1,[]]",
        "nope",
        r#"{"files":[]}"#,
    ] {
        assert_eq!(
            SourceMap::from_json(unreadable),
            Err(SourceMapError::Unreadable)
        );
    }
}

#[test]
fn sourcemap_path_is_in_the_output_root() {
    assert_eq!(
        sidecar_path(Path::new("dist"), "claude-code"),
        Path::new("dist/.weaft/claude-code.sourcemap.json")
    );
}

#[test]
fn legacy_v1_wire_encoding_still_omits_the_omitted_field() {
    let old = "{\n  \"version\": 1,\n  \"files\": []\n}\n";
    let map = SourceMap::from_json(old).unwrap();
    assert_eq!(map.to_json(), old);
}

#[test]
fn v1_reader_rejects_invalid_omission_shapes() {
    for omitted in [
        json!("not a list"),
        json!([{"path": "guide.md", "source_path": "guide.md"}]),
        json!([{"path": "guide.md", "source_path": "guide.md", "when": true}]),
    ] {
        let value = json!({"version": 1, "files": [], "omitted": omitted});
        assert_eq!(
            SourceMap::from_json(&value.to_string()),
            Err(SourceMapError::Unreadable),
            "{value}"
        );
    }

    let unsupported = r#"{"version":99,"files":[],"omitted":42}"#;
    assert_eq!(
        SourceMap::from_json(unsupported),
        Err(SourceMapError::UnsupportedVersion(99))
    );
}
