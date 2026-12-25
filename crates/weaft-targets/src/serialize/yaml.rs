//! YAML-frontmatter, `.mdc`, and plain-Markdown framing.
//!
//! The framing here must reproduce the v1 `yaml::frontmatter()` bytes exactly so the
//! claude-code / cursor / agents-md snapshots stay byte-identical through the migration.
//! The byte format is the one v1's `crate::yaml::frontmatter` produced: a zero-indent block
//! sequence (`- Read`), `yaml_serde`'s single-quoted globs, the `---`-fenced block, then a
//! single blank line before the body.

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
        // v1 joined the `---\n`-terminated block to the body with a single `\n`, yielding exactly
        // one blank line between the closing fence and the body. Reproduced byte-for-byte so the
        // claude-code / cursor snapshots stay identical through the migration.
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
/// emitted key order equal to the field-map declaration order (C-DETERMINISM). This mirrors v1's
/// `crate::yaml::frontmatter` exactly — the bytes the existing snapshots are pinned to.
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
