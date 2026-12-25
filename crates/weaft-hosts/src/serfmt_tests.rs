use super::*;

/// Each variant paired with the snake_case label it must serialize to. These labels
/// surface in `{{ host.* }}` introspection, so they are a stable contract.
const CASES: [(SerFormat, &str); 5] = [
    (
        SerFormat::YamlFrontmatterMarkdown,
        "yaml_frontmatter_markdown",
    ),
    (SerFormat::Mdc, "mdc"),
    (SerFormat::PlainMarkdown, "plain_markdown"),
    (SerFormat::Toml, "toml"),
    (SerFormat::Json, "json"),
];

#[test]
fn serializes_to_snake_case_labels() {
    for (variant, label) in CASES {
        // A bare enum variant serializes to a YAML scalar string; the serde rename is
        // what makes the matrix label deterministic in `{{ host.* }}` introspection.
        let yaml = yaml_serde::to_string(&variant)
            .expect("SerFormat must serialize")
            .trim()
            .to_owned();
        assert_eq!(
            yaml, label,
            "{variant:?} must serialize to the snake_case label {label:?}",
        );
    }
}
