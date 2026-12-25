use yaml_serde::Value;

use super::parse;

#[test]
fn parse_error_uses_the_file_line_and_yaml_column() {
    let frontmatter = parse("---\nname: example\ndescription: Example\nbad: @\n---\n")
        .expect("leading frontmatter");
    assert_eq!(frontmatter.start_line, 2);
    assert!(frontmatter.mapping.is_none());

    let error = frontmatter.error.expect("invalid YAML produces an error");
    assert_eq!((error.line, error.column), (Some(4), Some(6)));
    assert!(!error.message.is_empty());
}

#[test]
fn key_lines_report_plain_and_quoted_top_level_keys() {
    let frontmatter = parse(concat!(
        "---\n",
        "plain: value\n",
        "'single quoted': value\n",
        "\"double: quoted\": value\n",
        "parent:\n",
        "  plain: nested\n",
        "  child: nested\n",
        "---\n",
    ))
    .expect("leading frontmatter");
    assert!(frontmatter.error.is_none());
    let mapping = frontmatter.mapping.as_ref().expect("decoded YAML mapping");
    assert_eq!(mapping.get("plain").and_then(Value::as_str), Some("value"));
    assert_eq!(
        mapping.get("double: quoted").and_then(Value::as_str),
        Some("value"),
    );
    assert_eq!(
        mapping
            .get("parent")
            .and_then(|parent| parent.get("child"))
            .and_then(Value::as_str),
        Some("nested"),
    );

    assert_eq!(frontmatter.key_line("plain"), Some(2));
    assert_eq!(frontmatter.key_line("single quoted"), Some(3));
    assert_eq!(frontmatter.key_line("double: quoted"), Some(4));
    assert_eq!(frontmatter.key_line("parent"), Some(5));
    assert_eq!(frontmatter.key_line("child"), None);
}

#[test]
fn a_yaml_block_after_markdown_is_not_frontmatter() {
    assert!(parse("# Heading\n\n---\nname: example\n---\n").is_none());
}
