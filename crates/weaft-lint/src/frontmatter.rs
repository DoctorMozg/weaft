//! YAML frontmatter and file-relative source locations.

use std::cell::OnceCell;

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
    duplicates: OnceCell<Vec<DuplicateKey>>,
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
        duplicates: OnceCell::new(),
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

/// A repeated YAML mapping key with its mapping path and repeated occurrence.
pub(crate) struct DuplicateKey {
    pub path: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

struct KeyOccurrence {
    address: Vec<usize>,
    path: String,
    key: Value,
    repeated: bool,
}

/// Keep mapping keys in encounter order even when the host YAML value decoder rejects them.
struct KeyReader<'a> {
    keys: &'a mut Vec<KeyOccurrence>,
    address: Vec<usize>,
    path: String,
}

impl<'de> serde::de::DeserializeSeed<'de> for KeyReader<'_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> serde::de::Visitor<'de> for KeyReader<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a YAML value")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let mut seen = std::collections::HashSet::new();
        let mut index = 0;
        while let Some(key) = map.next_key::<Value>()? {
            let mut address = self.address.clone();
            address.push(index);
            index += 1;
            let path = mapping_key_path(&self.path, &key);
            self.keys.push(KeyOccurrence {
                address: address.clone(),
                path: path.clone(),
                repeated: !seen.insert(key.clone()),
                key,
            });
            map.next_value_seed(KeyReader {
                keys: self.keys,
                address,
                path,
            })?;
        }
        Ok(())
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        for index in 0.. {
            let mut address = self.address.clone();
            address.push(index);
            let path = format!("{}[{index}]", self.path);
            if seq
                .next_element_seed(KeyReader {
                    keys: self.keys,
                    address,
                    path,
                })?
                .is_none()
            {
                break;
            }
        }
        Ok(())
    }

    fn visit_enum<A: serde::de::EnumAccess<'de>>(self, data: A) -> Result<(), A::Error> {
        use serde::de::VariantAccess as _;
        let (_, variant) = data.variant::<serde::de::IgnoredAny>()?;
        variant.newtype_variant_seed(self)
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
}

fn mapping_key_path(parent: &str, key: &Value) -> String {
    let name = match key {
        Value::String(value) => value.clone(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::Null => "null".to_owned(),
        _ => "[complex key]".to_owned(),
    };
    if parent.is_empty() {
        name
    } else {
        format!("{parent}.{name}")
    }
}

fn read_keys(raw: &str) -> Result<Vec<KeyOccurrence>, serde_yaml_ng::Error> {
    use serde::de::DeserializeSeed as _;

    let mut keys = Vec::new();
    KeyReader {
        keys: &mut keys,
        address: Vec::new(),
        path: String::new(),
    }
    .deserialize(serde_yaml_ng::Deserializer::from_str(raw))?;
    Ok(keys)
}

impl Frontmatter {
    /// Locate actual duplicate YAML keys without treating quoted or block-scalar text as syntax.
    pub(crate) fn duplicate_keys(&self) -> &[DuplicateKey] {
        self.duplicates.get_or_init(|| self.find_duplicate_keys())
    }

    fn find_duplicate_keys(&self) -> Vec<DuplicateKey> {
        if self.error.is_none() {
            return Vec::new();
        }
        let Ok(keys) = read_keys(&self.raw) else {
            return Vec::new();
        };
        let mut marker = "__weaft_lint_duplicate_location__".to_owned();
        while self.raw.contains(&marker) {
            marker.push('_');
        }
        let mut reported = std::collections::HashSet::new();
        keys.into_iter()
            .filter(|key| key.repeated)
            .filter_map(|key| {
                let location = self.repeated_key_location(&key, &marker);
                if location.is_some_and(|location| !reported.insert(location)) {
                    return None;
                }
                Some(DuplicateKey {
                    path: key.path,
                    line: location.map(|(line, _)| line),
                    column: location.map(|(_, column)| column),
                })
            })
            .collect()
    }

    fn repeated_key_location(&self, key: &KeyOccurrence, marker: &str) -> Option<(usize, usize)> {
        let replacement = format!("\"{marker}\"");
        let mut offset = 0;
        for (index, line) in self.raw.split_inclusive('\n').enumerate() {
            let line_offset = offset;
            offset += line.len();
            let text = line.trim_end_matches(['\r', '\n']);
            let starts = std::iter::once(0).chain(
                text.match_indices(['{', ',', '-', '?'])
                    .map(|(separator, _)| separator + 1),
            );
            for start in starts {
                let tail = text[start..].trim_start_matches([' ', '\t']);
                let Some(token) = duplicate_key_token(tail, &key.key) else {
                    continue;
                };
                let column = text.len() - tail.len();
                let start = line_offset + column;
                let mut source = self.raw.clone();
                source.replace_range(start..start + token.len(), &replacement);
                if read_keys(&source).is_ok_and(|keys| {
                    keys.iter().any(|candidate| {
                        candidate.address == key.address && candidate.key.as_str() == Some(marker)
                    })
                }) {
                    return Some((self.start_line + index, text[..column].chars().count() + 1));
                }
            }
        }
        None
    }
}

fn duplicate_key_token<'a>(tail: &'a str, key: &Value) -> Option<&'a str> {
    if let Some(text) = key.as_str() {
        return key_token(tail, text);
    }
    tail.match_indices([':', ',', '}', '#'])
        .map(|(index, _)| index)
        .chain(std::iter::once(tail.len()))
        .map(|end| tail[..end].trim_end_matches([' ', '\t']))
        .filter(|token| !token.is_empty())
        .find(|token| serde_yaml_ng::from_str::<Value>(token).is_ok_and(|parsed| &parsed == key))
}
