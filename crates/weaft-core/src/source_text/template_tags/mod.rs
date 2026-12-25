//! Boundaries for the default MiniJinja block syntax. The engine still parses expressions.

mod blocks;
mod delimiters;
mod frames;
mod recovery;

use minijinja::Environment;
use std::borrow::Cow;

pub(crate) use blocks::{Blocks, quoted_end};

pub(crate) const INCLUDE_GUARD: &str = "__weaft_include_guard";

pub(crate) fn guard_includes(source: &str) -> Cow<'_, str> {
    let mut rendered = String::new();
    let mut copied = 0;
    // The VM shares its Include instruction with imports, so guard just the include operand.
    let expressions = Environment::new();
    for block in Blocks::new(source) {
        let body = &source[block.clone()];
        let (tag, argument) = split_tag(body);
        if tag != "include" {
            continue;
        }
        let Some(operand) = include_operand(&expressions, argument) else {
            // The original template parser owns the error for a malformed statement.
            continue;
        };
        let start = block.end - argument.len();
        let end = start + operand.len();
        rendered.push_str(&source[copied..start]);
        rendered.push('(');
        rendered.push_str(&source[start..end]);
        rendered.push_str(") | ");
        rendered.push_str(INCLUDE_GUARD);
        rendered.push(' ');
        copied = end;
    }
    if copied == 0 {
        Cow::Borrowed(source)
    } else {
        rendered.push_str(&source[copied..]);
        Cow::Owned(rendered)
    }
}

pub(crate) fn split_tag(body: &str) -> (&str, &str) {
    let body = body.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
    let end = body
        .bytes()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == b'_')
        .count();
    (
        &body[..end],
        body[end..].trim_start_matches(|ch: char| ch.is_ascii_whitespace()),
    )
}

fn include_operand<'s>(env: &Environment<'s>, argument: &'s str) -> Option<&'s str> {
    if env.compile_expression(argument).is_ok() {
        return Some(argument.trim_end_matches(|ch: char| ch.is_ascii_whitespace()));
    }
    for (end, ch) in argument.char_indices().rev() {
        if !matches!(ch, 'i' | 'w') || end == 0 || !include_modifiers(&argument[end..]) {
            continue;
        }
        let operand = argument[..end].trim_end_matches(|ch: char| ch.is_ascii_whitespace());
        // MiniJinja accepts `1ignore` as two tokens but keeps `name1ignore` as one.
        if env.compile_expression(operand).is_ok()
            && Environment::new()
                .template_from_str(&format!("{{% include {argument} %}}"))
                .is_ok()
        {
            return Some(operand);
        }
    }
    None
}

fn include_modifiers(suffix: &str) -> bool {
    let words: Vec<_> = suffix.split_ascii_whitespace().collect();
    matches!(
        words.as_slice(),
        [] | ["ignore", "missing"]
            | ["with" | "without", "context"]
            | ["ignore", "missing", "with" | "without", "context"]
            | ["with" | "without", "context", "ignore", "missing"]
    )
}

pub(crate) fn literal_name<'s>(
    env: &Environment<'s>,
    tag: &str,
    argument: &'s str,
) -> Option<String> {
    let bytes = argument.as_bytes();
    let first = bytes
        .iter()
        .position(|&ch| ch != b'(' && !ch.is_ascii_whitespace())?;
    if !matches!(bytes[first], b'\'' | b'"') {
        return None;
    }
    let mut end = quoted_end(bytes, first)?;
    let mut rest = argument[end..].trim_start();
    // MiniJinja treats consecutive quoted tokens as one string literal.
    while rest.starts_with(['\'', '"']) {
        end = quoted_end(bytes, argument.len() - rest.len())?;
        rest = argument[end..].trim_start();
    }
    for _ in argument[..first].matches('(') {
        rest = rest.strip_prefix(')')?.trim_start();
    }
    let valid = match tag {
        "include" => include_modifiers(rest),
        "import" => split_tag(rest).0 == "as",
        "from" => split_tag(rest).0 == "import",
        "extends" => rest.is_empty(),
        _ => false,
    };
    if !valid {
        return None;
    }
    // Let MiniJinja decode quoted escapes exactly as it does for the real template.
    env.compile_expression(&argument[first..end])
        .ok()?
        .eval(())
        .ok()?
        .as_str()
        .map(str::to_owned)
}
