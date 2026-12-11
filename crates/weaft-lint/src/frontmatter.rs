//! YAML frontmatter and file-relative source locations.

use serde_yaml_ng::{Mapping, Value};

/// The contents and parse result of a leading YAML block.
pub struct Frontmatter {
    /// File line of the first YAML line.
    pub start_line: usize,
    /// YAML between the frontmatter fences.
    pub raw: String,
    /// Parsed mapping, if the YAML document is a mapping.
    pub mapping: Option<Mapping>,
    /// YAML parse failure, if any.
    pub error: Option<ParseError>,
}

/// YAML diagnostic with coordinates relative to the containing file.
pub struct ParseError {
    /// File line reported by the parser.
    pub line: Option<usize>,
    /// Column reported by the parser.
    pub column: Option<usize>,
    /// Original diagnostic message.
    pub message: String,
}

impl Frontmatter {
    /// Find a plain or quoted top-level key on a single line.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "schema rules report locations by key")
    )]
    pub fn key_line(&self, key: &str) -> Option<usize> {
        let mapping = self.mapping.as_ref()?;
        if !mapping.contains_key(key) {
            return None;
        }

        let mut marker = String::from("__weaft_lint_key_line__");
        while mapping.contains_key(marker.as_str()) {
            marker.push('_');
        }
        let replacement = format!("\"{marker}\"");

        let mut offset = 0;
        for (index, line) in self.raw.split_inclusive('\n').enumerate() {
            let line_offset = offset;
            offset += line.len();
            let text = line.trim_end_matches(['\r', '\n']);
            let starts = std::iter::once(0).chain(
                text.match_indices(['{', ','])
                    .map(|(separator, _)| separator + 1),
            );

            for start in starts {
                let tail = text[start..].trim_start_matches([' ', '\t']);
                let Some(token) = key_token(tail, key) else {
                    continue;
                };
                let start = line_offset + text.len() - tail.len();

                // Reparse the candidate so only declarations in the root mapping match.
                let mut source = self.raw.clone();
                source.replace_range(start..start + token.len(), &replacement);
                if matches!(
                    serde_yaml_ng::from_str::<Value>(&source),
                    Ok(Value::Mapping(candidate)) if candidate.contains_key(marker.as_str())
                        && !candidate.contains_key(key)
                ) {
                    return Some(self.start_line + index);
                }
            }
        }
        None
    }
}

/// Match a potential block entry, flow entry, or bare flow key on this line.
fn key_token<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.match_indices([':', ',', '}', '#'])
        .map(|(index, _)| index)
        .chain(std::iter::once(text.len()))
        .find_map(|end| {
            let candidate = text[..end].trim_end_matches([' ', '\t']);
            let matches = if let Some(quote @ (b'\'' | b'"')) = text.as_bytes().first() {
                candidate.as_bytes().last() == Some(quote)
                    && serde_yaml_ng::from_str::<String>(candidate)
                        .is_ok_and(|decoded| decoded == key)
            } else {
                !candidate.is_empty() && candidate == key
            };
            matches.then_some(candidate)
        })
}

/// Parse a leading, fenced YAML block, leaving other Markdown untouched.
pub fn parse(contents: &str) -> Option<Frontmatter> {
    let contents = contents.strip_prefix('\u{feff}').unwrap_or(contents);
    let source = contents.strip_prefix("---")?;
    let raw = source
        .strip_prefix('\n')
        .or_else(|| source.strip_prefix("\r\n"))?;
    let opening_line_break = source.len() - raw.len();
    let mut end = 0;
    for line in raw.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            return Some(parse_block(
                &source[..opening_line_break + end],
                &raw[..end],
            ));
        }
        end += line.len();
    }
    None
}

/// Keep the opening line break in the parser input so all marks use file lines.
fn parse_block(source: &str, raw: &str) -> Frontmatter {
    let (mapping, error) = match serde_yaml_ng::from_str::<Value>(source) {
        Ok(Value::Mapping(mapping)) => (Some(mapping), None),
        Ok(_) => (None, None),
        Err(error) => {
            let location = error.location();
            let line = location.as_ref().map(serde_yaml_ng::Location::line);
            let column = location.as_ref().map(serde_yaml_ng::Location::column);
            (
                None,
                Some(ParseError {
                    line,
                    column,
                    message: error.to_string(),
                }),
            )
        },
    };
    Frontmatter {
        start_line: 2,
        raw: raw.to_owned(),
        mapping,
        error,
    }
}

#[cfg(test)]
mod tests {
    use serde_yaml_ng::Value;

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
}

#[cfg(test)]
mod flow_key_regression {
    use super::parse;

    #[test]
    fn root_flow_keys_have_locations_but_nested_keys_and_scalar_text_do_not() {
        let compact = parse(
            "---\n{details: {shadow: hidden}, prose: 'fake: text, stray', name: top, 'description': example}\n---\n",
        )
        .expect("leading frontmatter");
        assert_eq!(compact.key_line("name"), Some(2));
        assert_eq!(compact.key_line("description"), Some(2));
        for non_key in ["shadow", "fake", "stray"] {
            assert_eq!(compact.key_line(non_key), None);
        }

        let shorthand = parse(concat!(
            "---\n",
            "{\n",
            "  details: {name: hidden},\n",
            "  prose: 'name, other',\n",
            "  name # plain shorthand\n",
            "  , 'other' # quoted shorthand\n",
            "}\n",
            "---\n",
        ))
        .expect("leading frontmatter");
        assert_eq!(shorthand.key_line("name"), Some(5));
        assert_eq!(shorthand.key_line("other"), Some(6));
    }
}
