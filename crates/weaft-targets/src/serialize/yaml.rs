//! YAML-frontmatter, `.mdc`, and plain-Markdown framing.
//!
//! The claude-code / cursor / agents-md snapshots pin these bytes: a zero-indent block sequence
//! (`- Read`), `yaml_serde`'s single-quoted globs, the `---`-fenced block, then one blank line
//! before the body.

use crate::serialize::Serializer;
use yaml_serde::{Mapping, Value};

/// `YamlFrontmatterMarkdown` / `Mdc` framing: a `---`-fenced YAML block built from the ordered
/// fields, then one blank line, then the rendered body.
///
/// Both formats share this shape (Cursor's `.mdc` is a YAML-frontmatter Markdown variant), so
/// one impl serves both [`weaft_hosts::serfmt::SerFormat`] variants.
pub struct YamlFrontmatter;

impl Serializer for YamlFrontmatter {
    fn frame(&self, fields: &[(String, Value)], body: &str) -> String {
        let fm = frontmatter_block(fields);
        // The block ends in `---\n`, so the single `\n` leaves one blank line before the body.
        format!("{fm}\n{body}")
    }
}

/// `PlainMarkdown` framing: the rendered body verbatim, with no frontmatter fence.
///
/// This is the merged `AGENTS.md` / `CLAUDE.md` instruction shape; the fields are intentionally
/// ignored (the matching capability cells declare an empty field-map).
pub struct PlainMarkdown;

impl Serializer for PlainMarkdown {
    fn frame(&self, _fields: &[(String, Value)], body: &str) -> String {
        body.to_string()
    }
}

/// Build the `---\n<yaml>---\n` frontmatter block from ordered key/value pairs.
///
/// A [`Mapping`] preserves insertion order, so feeding the fields in `map`-stage order makes the
/// emitted key order equal to the field-map declaration order (C-DETERMINISM).
fn frontmatter_block(fields: &[(String, Value)]) -> String {
    let mut map = Mapping::new();
    for (key, value) in fields {
        map.insert(Value::String(key.clone()), value.clone());
    }
    let body = yaml_serde::to_string(&Value::Mapping(map)).unwrap_or_default();
    format!("---\n{body}---\n")
}

#[cfg(test)]
#[path = "yaml_tests.rs"]
mod tests;
