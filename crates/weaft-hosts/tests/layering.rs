//! Keep the crate's modules layered and its production files small.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::{fs, io};

const MAX_FILE_LINES: usize = 400;

/// Each module with the modules it may name, lowest layer first.
const LAYERS: &[(&str, &[&str])] = &[
    ("kind", &[]),
    ("serfmt", &[]),
    ("tokens", &[]),
    ("ordered_json", &[]),
    ("hooks", &[]),
    ("rules", &[]),
    ("sourcemap", &[]),
    ("model_aliases", &["kind"]),
    ("budget", &["tokens"]),
    (
        "capability",
        &["budget", "hooks", "kind", "serfmt", "tokens"],
    ),
    ("operations", &["capability", "kind"]),
    ("variants", &["capability"]),
];

fn production_files() -> io::Result<Vec<PathBuf>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut pending = vec![root];
    let mut files = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension() == Some(OsStr::new("rs"))
                && !path.to_string_lossy().ends_with("_tests.rs")
            {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The top-level module a file belongs to, and whether it sits directly in `src/`.
fn module_of(path: &Path) -> (String, bool) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let relative = path.strip_prefix(src).expect("file lives under src");
    let first = relative.iter().next().expect("non-empty path");
    let name = Path::new(first)
        .file_stem()
        .expect("path component has a stem")
        .to_string_lossy()
        .into_owned();
    (name, relative.components().count() == 1)
}

fn leading_ident(text: &str) -> &str {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    &text[..end]
}

/// Modules named after `prefix::`, including each member of a `prefix::{a, b::c}` group.
fn names_after<'a>(source: &'a str, prefix: &str) -> Vec<&'a str> {
    let mut names = Vec::new();
    for (at, _) in source.match_indices(prefix) {
        let rest = &source[at + prefix.len()..];
        if let Some(group) = rest.strip_prefix('{') {
            let group = group.split('}').next().unwrap_or_default();
            names.extend(group.split(',').map(|item| leading_ident(item.trim())));
        } else {
            names.push(leading_ident(rest));
        }
    }
    names
}

#[test]
fn modules_only_name_lower_layers() -> io::Result<()> {
    let layers: BTreeMap<&str, &[&str]> = LAYERS.iter().copied().collect();
    let mut violations = BTreeSet::new();

    for path in production_files()? {
        let (module, top_level) = module_of(&path);
        if module == "lib" {
            continue;
        }
        let Some(allowed) = layers.get(module.as_str()) else {
            violations.insert(format!("{module}: not listed in LAYERS"));
            continue;
        };
        let source = fs::read_to_string(&path)?;
        let mut named = names_after(&source, "crate::");
        if top_level {
            named.extend(names_after(&source, "super::"));
        }
        for name in named {
            if layers.contains_key(name) && name != module && !allowed.contains(&name) {
                violations.insert(format!("{module} names {name}"));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "module layering broken: {violations:?}"
    );
    Ok(())
}

#[test]
fn production_files_stay_within_the_size_cap() -> io::Result<()> {
    let mut oversized = Vec::new();
    for path in production_files()? {
        let lines = fs::read_to_string(&path)?.lines().count();
        if lines > MAX_FILE_LINES {
            oversized.push(format!("{} has {lines} lines", path.display()));
        }
    }
    assert!(
        oversized.is_empty(),
        "files over {MAX_FILE_LINES} lines: {oversized:?}"
    );
    Ok(())
}
