//! Static rules for `template_imports` entries. They run before any file is touched.

use super::{OPS_MODULE, OPS_PUBLIC, fragment_closure};
use crate::diag::WeftError;
use crate::ir::TemplateImport;
use std::collections::BTreeMap;
use std::path::Path;

/// Names that already mean something in every body: the auto-imported operations.
const RESERVED_IMPORTS: &[&str] = &["ask", "dispatch"];
const CONTEXT_NAMES: &[&str] = &["skill", "agent", "project", "host", "params", "plugin"];
// `in` and `not` break the binding prelude; the other words are reserved for consistency.
const RESERVED_WORDS: &[&str] = &[
    "caller", "loop", "self", "super", "varargs", "kwargs", "true", "false", "none", "True",
    "False", "None", "in", "not", "and", "or", "is", "if", "else",
];
/// Globals the compiler registers on top of MiniJinja's defaults.
const WEAFT_GLOBALS: &[&str] = &["host_is", "weaft_codex_dispatch"];

/// Static rules, then the closure file checks. Called after `weaft.yaml` deserializes.
pub(crate) fn check(project_root: &Path, imports: &[TemplateImport]) -> Result<(), WeftError> {
    fragment_closure(project_root, imports).map(drop)
}

/// Rules 1 and 2 for every entry, in manifest order; the first failure wins.
pub(super) fn check_static(imports: &[TemplateImport]) -> Result<(), WeftError> {
    let minijinja_globals = minijinja::Environment::new();
    let mut sources = BTreeMap::new();
    let mut names = BTreeMap::new();
    for (index, import) in imports.iter().enumerate() {
        let fail = |message: String| WeftError::TemplateImport {
            entry: index,
            message,
        };
        check_from(import, index, &mut sources).map_err(fail)?;
        for name in &import.names {
            check_name(name, &import.from, &minijinja_globals).map_err(fail)?;
            if let Some(first) = names.get(name.as_str()) {
                return Err(fail(format!(
                    "duplicate name `{name}` (first declared in entry {first})"
                )));
            }
            names.insert(name.as_str(), index);
        }
    }
    Ok(())
}

fn check_from<'a>(
    import: &'a TemplateImport,
    index: usize,
    sources: &mut BTreeMap<&'a str, usize>,
) -> Result<(), String> {
    let from = import.from.as_str();
    if is_raw_variant(from) {
        return Err(format!("raw variant: {from}"));
    }
    if from != OPS_MODULE && !is_fragment_path(from) {
        return Err(format!("invalid `from` `{from}`"));
    }
    if let Some(first) = sources.get(from) {
        return Err(format!(
            "duplicate `from` `{from}` (first declared in entry {first})"
        ));
    }
    sources.insert(from, index);
    if import.names.is_empty() {
        return Err(format!("`names` is empty for `{from}`"));
    }
    Ok(())
}

fn check_name(name: &str, from: &str, minijinja: &minijinja::Environment) -> Result<(), String> {
    if !is_identifier(name) {
        return Err(format!("invalid name `{name}`"));
    }
    if name.starts_with('_') {
        return Err(format!("private name `{name}`"));
    }
    if RESERVED_IMPORTS.contains(&name) {
        return Err(format!("reserved import `{name}`"));
    }
    if CONTEXT_NAMES.contains(&name) {
        return Err(format!("context name `{name}`"));
    }
    if RESERVED_WORDS.contains(&name) {
        return Err(format!("reserved word `{name}`"));
    }
    if WEAFT_GLOBALS.contains(&name) || minijinja.globals().any(|(global, _)| global == name) {
        return Err(format!("compiler global `{name}`"));
    }
    if from == OPS_MODULE && OPS_PUBLIC.binary_search(&name).is_err() {
        return Err(format!(
            "`{name}` is not a public operation of `{OPS_MODULE}`"
        ));
    }
    Ok(())
}

/// Manifest imports use logical names, so reject source paths containing a variant marker.
pub(super) fn is_raw_variant(path: &str) -> bool {
    path.split('/').any(|segment| segment.contains("##"))
}

/// `fragments/` followed by segments of `[A-Za-z0-9._-]+`, none `.` or `..`.
pub(super) fn is_fragment_path(path: &str) -> bool {
    path.strip_prefix("fragments/").is_some_and(|rest| {
        rest.split('/').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'_' | b'-'))
        })
    })
}

fn is_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
}

#[cfg(test)]
#[path = "validate_tests.rs"]
mod tests;
