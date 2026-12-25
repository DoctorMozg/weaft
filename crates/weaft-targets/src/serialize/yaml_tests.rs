use crate::serialize::frame;
use weaft_hosts::serfmt::SerFormat;
use yaml_serde::Value;

/// A YAML string scalar — mirrors `yaml::s` so test data reads like the matrix output.
fn s(value: &str) -> Value {
    Value::String(value.to_string())
}

/// A YAML sequence of strings.
fn seq(items: &[&str]) -> Value {
    Value::Sequence(items.iter().map(|i| s(i)).collect())
}

/// The claude-code skill field set, in field-map order: `name`, then the recased
/// `allowed-tools` carrying a `[Read, Bash]` sequence.
fn claude_skill_fields() -> Vec<(String, Value)> {
    vec![
        ("name".to_string(), s("x")),
        ("allowed-tools".to_string(), seq(&["Read", "Bash"])),
    ]
}

/// **The keystone test.** YAML framing must be byte-identical to what the v1
/// `yaml::frontmatter()` helper produced followed by `\n<body>` — the exact string the
/// `safe-deleter` claude-code snapshot is built from. Pinned by running the real v1
/// helper: `frontmatter()` emits `---\n<yaml>---\n` (a zero-indent block sequence), and
/// the v1 backend joins it to the body with a single `\n`.
#[test]
fn yaml_framing_equals_v1_frontmatter_bytes() {
    let out = frame(
        SerFormat::YamlFrontmatterMarkdown,
        &claude_skill_fields(),
        "BODY",
    );

    // This literal is the verbatim output of the v1 `yaml::frontmatter()` helper plus
    // the backend's `format!("{fm}\n{body}")` join — captured from the live v1 code.
    let expected = "---\nname: x\nallowed-tools:\n- Read\n- Bash\n---\n\nBODY";
    assert_eq!(
        out, expected,
        "YAML framing must reproduce v1 bytes exactly"
    );
}

/// A single scalar field frames to `---\nname: x\n---\n\nBODY` — guards the newline
/// layout (one blank line between the closing fence and the body) for the minimal case.
#[test]
fn yaml_framing_single_field_layout() {
    let fields = vec![("name".to_string(), s("x"))];
    let out = frame(SerFormat::YamlFrontmatterMarkdown, &fields, "BODY");

    assert_eq!(out, "---\nname: x\n---\n\nBODY");
}

/// The closing fence is followed by exactly one blank line, then the body verbatim — no
/// trailing-newline normalization, no double blank line. (Regression guard against an
/// off-by-one in the fence/body join.)
#[test]
fn yaml_framing_has_single_blank_line_before_body() {
    let fields = vec![("name".to_string(), s("x"))];
    let out = frame(
        SerFormat::YamlFrontmatterMarkdown,
        &fields,
        "# Heading\n\nText",
    );

    assert_eq!(out, "---\nname: x\n---\n\n# Heading\n\nText");
}

/// An empty field set still frames as a valid (empty) frontmatter block. yaml_serde
/// renders an empty mapping as `{}\n`, so the v1 helper yields `---\n{}\n---\n`; the
/// framing must not panic and must keep the body.
#[test]
fn yaml_framing_empty_fields_keeps_body() {
    let fields: Vec<(String, Value)> = Vec::new();
    let out = frame(SerFormat::YamlFrontmatterMarkdown, &fields, "BODY");

    assert_eq!(out, "---\n{}\n---\n\nBODY");
}

/// Cursor `.mdc` framing carries the same YAML-frontmatter + body shape as the
/// `safe-deleter` cursor snapshot: `description`, a single-quoted glob sequence, and the
/// camelCase `alwaysApply` bool. Pinned from the live v1 helper — note yaml_serde
/// single-quotes `'**/*'` and renders `alwaysApply: false` inline.
#[test]
fn mdc_framing_matches_cursor_snapshot_shape() {
    let fields = vec![
        ("description".to_string(), s("desc")),
        ("globs".to_string(), seq(&["**/*"])),
        ("alwaysApply".to_string(), Value::Bool(false)),
    ];
    let out = frame(SerFormat::Mdc, &fields, "BODY");

    let expected = "---\ndescription: desc\nglobs:\n- '**/*'\nalwaysApply: false\n---\n\nBODY";
    assert_eq!(
        out, expected,
        "Mdc framing must reproduce v1 cursor bytes exactly"
    );
}

/// `.mdc` framing emits the `alwaysApply` key (not `always_apply`) and never injects a
/// `name` key the caller did not provide — the recasing/key-set is the field-map's job,
/// the serializer must pass the keys through verbatim.
#[test]
fn mdc_framing_preserves_provided_keys_only() {
    let fields = vec![
        ("description".to_string(), s("desc")),
        ("alwaysApply".to_string(), Value::Bool(true)),
    ];
    let out = frame(SerFormat::Mdc, &fields, "BODY");

    assert_eq!(
        out,
        "---\ndescription: desc\nalwaysApply: true\n---\n\nBODY"
    );
}

/// PlainMarkdown framing emits the body with NO `---` frontmatter fence — the agents-md /
/// instruction shape. Matches the `hello` agents-md snapshot, whose emitted content is the
/// rendered body alone (no frontmatter).
#[test]
fn plain_markdown_emits_body_without_frontmatter() {
    let out = frame(SerFormat::PlainMarkdown, &claude_skill_fields(), "BODY");

    assert_eq!(out, "BODY", "PlainMarkdown must emit only the body");
    assert!(
        !out.contains("---"),
        "PlainMarkdown must not emit a frontmatter fence"
    );
}

/// PlainMarkdown ignores the fields entirely — agents-md has an empty field-map, but even
/// if fields are passed they must not leak into the output.
#[test]
fn plain_markdown_ignores_fields() {
    let out = frame(
        SerFormat::PlainMarkdown,
        &claude_skill_fields(),
        "# Hello\n\nWorld",
    );

    assert_eq!(out, "# Hello\n\nWorld");
    assert!(
        !out.contains("allowed-tools"),
        "fields must not leak into PlainMarkdown"
    );
}
