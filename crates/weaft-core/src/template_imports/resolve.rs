//! Import-free operations (ADR-0046): a bare `confirm(…)` calls the author's `confirm` when it
//! has a value and the built-in otherwise, without adding a name templates can see.

use super::{OPS_MODULE, OPS_PUBLIC};
use crate::ir::TemplateImport;
use crate::source_text::template_tags::{Blocks, quoted_end, split_tag};
use minijinja::value::Value;
use minijinja::{Environment, Error, State};
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::ops::Range;

const RESOLVE: &str = "__weaft_operation";
const PARK: &str = "__weaft_operations";

/// Imports the built-ins into a render temp, which macros and includes share.
pub(crate) const OPERATIONS_PRELUDE: &str = "{%- with -%}\
    {%- import \"weaft/ops.j2\" as _weaft_module -%}{{- __weaft_operations(_weaft_module) -}}\
    {%- endwith -%}{# #}";

fn is_operation(name: &str) -> bool {
    matches!(name, "ask" | "dispatch") || OPS_PUBLIC.binary_search(&name).is_ok()
}

/// Send each bare operation call through the lookup that falls back to the built-in.
pub(crate) fn resolve_calls(source: &str) -> Cow<'_, str> {
    let mut resolved = String::new();
    let mut copied = 0;
    for call in bare_calls(source) {
        let name = &source[call.clone()];
        resolved.push_str(&source[copied..call.start]);
        let _ = write!(resolved, "{RESOLVE}({name}, \"{name}\")");
        copied = call.end;
    }
    if copied == 0 {
        return Cow::Borrowed(source);
    }
    resolved.push_str(&source[copied..]);
    Cow::Owned(resolved)
}

/// Whether `source` calls an operation from `weaft/ops.j2` that `imports` doesn't take elsewhere.
pub(crate) fn calls_public_operation(source: &str, imports: &[TemplateImport]) -> bool {
    let helpers = project_helpers(imports);
    bare_calls(source).into_iter().any(|call| {
        let name = &source[call];
        OPS_PUBLIC.binary_search(&name).is_ok() && !helpers.contains(name)
    })
}

/// Whether `source` makes a bare call to the built-in `ask`.
pub(crate) fn calls_ask(source: &str) -> bool {
    bare_calls(source)
        .into_iter()
        .any(|call| &source[call] == "ask")
}

/// Install the functions that [`OPERATIONS_PRELUDE`] and [`resolve_calls`] rely on.
pub(crate) fn register_operations(env: &mut Environment<'static>, imports: &[TemplateImport]) {
    let helpers: BTreeSet<String> = project_helpers(imports)
        .into_iter()
        .map(str::to_owned)
        .collect();
    env.add_function(PARK, |state: &State<'_, '_>, module: Value| {
        state.set_temp(PARK, module);
        ""
    });
    env.add_function(
        RESOLVE,
        move |state: &State<'_, '_>, value: Value, name: &str| -> Result<Value, Error> {
            if !value.is_undefined() || helpers.contains(name) {
                return Ok(value);
            }
            state
                .get_temp(PARK)
                .map_or(Ok(value), |module| module.get_attr(name))
        },
    );
}

fn project_helpers(imports: &[TemplateImport]) -> BTreeSet<&str> {
    imports
        .iter()
        .filter(|import| import.from != OPS_MODULE)
        .flat_map(|import| import.names.iter().map(String::as_str))
        .collect()
}

/// Calls to operation names this source doesn't define itself.
fn bare_calls(source: &str) -> Vec<Range<usize>> {
    let tags: Vec<_> = Blocks::with_variables(source).collect();
    let own: BTreeSet<_> = tags
        .iter()
        .flat_map(|tag| defined_names(&source[tag.clone()]))
        .collect();
    let mut calls = Vec::new();
    for tag in tags {
        let body = &source[tag.clone()];
        let words = words(body);
        for (index, &(at, word)) in words.iter().enumerate() {
            let called = words.get(index + 1).is_some_and(|&(_, next)| next == "(");
            if called && is_operation(word) && !own.contains(word) && !other_use(&words[..index]) {
                let start = tag.start + at;
                calls.push(start..start + word.len());
            }
        }
    }
    calls
}

/// Whether the words before a name make it a method, filter, test or macro definition.
fn other_use(before: &[(usize, &str)]) -> bool {
    matches!(
        before,
        [.., (_, "." | "|" | "is" | "macro" | "filter")] | [.., (_, "is"), (_, "not")]
    )
}

/// Names a tag gives a meaning of its own. Listing too many only leaves a call unresolved.
fn defined_names(tag: &str) -> Vec<&str> {
    let (kind, argument) = split_tag(tag);
    let words: Vec<_> = words(argument).into_iter().map(|(_, word)| word).collect();
    let until = |stop: &str| {
        words
            .iter()
            .copied()
            .take_while(|word| *word != stop)
            .collect()
    };
    match kind {
        "from" | "import" => words,
        "set" => until("="),
        "for" => until("in"),
        "call" if words.first() == Some(&"(") => until(")"),
        "macro" => words
            .iter()
            .enumerate()
            .filter(|(index, _)| *index == 0 || words.get(index + 1) != Some(&"("))
            .map(|(_, word)| *word)
            .collect(),
        "with" => with_names(&words),
        _ => Vec::new(),
    }
}

/// The targets of `with a = …, b = …`, leaving out keyword arguments inside the values.
fn with_names<'s>(words: &[&'s str]) -> Vec<&'s str> {
    let mut depth = 0usize;
    let mut names = Vec::new();
    for pair in words.windows(2) {
        match pair[0] {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            name if depth == 0 && pair[1] == "=" => names.push(name),
            _ => {},
        }
    }
    names
}

/// Identifiers, quoted strings and single punctuation characters with their offsets.
fn words(body: &str) -> Vec<(usize, &str)> {
    let bytes = body.as_bytes();
    let mut words = Vec::new();
    let mut cursor = 0;
    while let Some(&ch) = bytes.get(cursor) {
        let start = cursor;
        cursor = match ch {
            b'\'' | b'"' => quoted_end(bytes, start).unwrap_or(bytes.len()),
            _ if in_identifier(ch) => bytes[start..]
                .iter()
                .position(|&ch| !in_identifier(ch))
                .map_or(bytes.len(), |len| start + len),
            _ => start + 1,
        };
        if !ch.is_ascii_whitespace() {
            words.push((start, &body[start..cursor]));
        }
    }
    words
}

fn in_identifier(ch: u8) -> bool {
    ch.is_ascii_alphanumeric() || ch == b'_' || !ch.is_ascii()
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;
