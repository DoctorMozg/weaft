//! Keep each crate's modules layered and its production files small.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::{fs, io};

const MAX_FILE_LINES: usize = 400;

/// Reported when a path stops at the crate root, since an alias of it can reach any module.
const CRATE_ROOT: &str = "the crate root";

/// A module with the modules it may name, lowest layer first.
type Layers = &'static [(&'static str, &'static [&'static str])];

/// Crates join this table once their modules are layered (SGO-218).
const CRATES: &[(&str, Layers)] = &[
    ("weaft-hosts", HOSTS),
    ("weaft-targets", TARGETS),
    ("weaft-lint", LINT),
];

const HOSTS: Layers = &[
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

const TARGETS: Layers = &[
    ("serialize", &[]),
    ("emitted", &[]),
    ("restrictions", &[]),
    ("portable_hooks", &[]),
    ("package", &["emitted"]),
    ("hooks", &["portable_hooks"]),
    ("target", &["emitted", "package", "serialize"]),
    ("opencode_plugin", &["package", "serialize"]),
    ("agents_md", &["emitted", "target"]),
    ("claude_code", &["target"]),
    ("cursor", &["target"]),
    ("codex", &["target"]),
    ("antigravity", &["restrictions", "target"]),
    ("pi", &["restrictions", "serialize", "target"]),
    (
        "opencode",
        &["emitted", "opencode_plugin", "package", "target"],
    ),
    (
        "registry",
        &[
            "agents_md",
            "antigravity",
            "claude_code",
            "codex",
            "cursor",
            "opencode",
            "pi",
            "target",
        ],
    ),
];

const LINT: Layers = &[
    ("file_kind", &[]),
    ("paths", &[]),
    ("frontmatter", &[]),
    ("cli", &[]),
    ("evidence", &[]),
    ("hosts", &["file_kind"]),
    ("finding", &["hosts"]),
    ("sourcemap", &["finding", "hosts"]),
    ("spec", &["finding", "hosts"]),
    ("error", &["finding"]),
    ("config", &["error", "finding", "hosts"]),
    ("discovery", &["file_kind", "hosts", "paths"]),
    (
        "context",
        &[
            "config",
            "discovery",
            "error",
            "evidence",
            "file_kind",
            "finding",
            "frontmatter",
            "hosts",
        ],
    ),
    (
        "walk",
        &["context", "discovery", "error", "file_kind", "paths"],
    ),
    (
        "emitted",
        &["context", "discovery", "error", "hosts", "paths", "walk"],
    ),
    (
        "inventory",
        &[
            "config",
            "context",
            "discovery",
            "emitted",
            "error",
            "file_kind",
            "hosts",
            "walk",
        ],
    ),
    ("markdown", &[]),
    (
        "rules",
        &[
            "config",
            "context",
            "discovery",
            "file_kind",
            "finding",
            "frontmatter",
            "hosts",
            "markdown",
            "paths",
            "spec",
            "walk",
        ],
    ),
    ("reference", &["hosts", "rules", "spec"]),
    (
        "run",
        &[
            "cli",
            "config",
            "context",
            "error",
            "evidence",
            "file_kind",
            "finding",
            "frontmatter",
            "hosts",
            "inventory",
            "paths",
            "rules",
            "sourcemap",
            "walk",
        ],
    ),
    (
        "embedded",
        &[
            "config",
            "context",
            "discovery",
            "evidence",
            "finding",
            "frontmatter",
            "hosts",
            "paths",
            "rules",
        ],
    ),
    ("output", &["cli", "finding", "run", "sourcemap"]),
    ("cli_runner", &["cli", "error", "finding", "output", "run"]),
];

struct SourceFile {
    path: PathBuf,
    /// The module path below the crate root, such as `["capability", "hosts"]`.
    module: Vec<String>,
    text: String,
}

fn production_files(crate_name: &str) -> io::Result<Vec<SourceFile>> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(crate_name)
        .join("src");
    let mut pending = vec![src.clone()];
    let mut files = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension() == Some(OsStr::new("rs"))
                && !path.to_string_lossy().ends_with("_tests.rs")
            {
                let relative = path.strip_prefix(&src).expect("file lives under src");
                files.push(SourceFile {
                    module: module_path(relative),
                    text: fs::read_to_string(&path)?,
                    path,
                });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn module_path(relative: &Path) -> Vec<String> {
    let mut module: Vec<String> = relative
        .with_extension("")
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect();
    if module.last().is_some_and(|name| name == "mod") {
        module.pop();
    }
    module
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The members of a `{a, b::{c, d}}` group, given the text after its opening brace.
fn group_members(text: &str) -> Vec<&str> {
    let mut members = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => {
                members.push(&text[start..at]);
                break;
            },
            '}' => depth -= 1,
            ',' if depth == 0 => {
                members.push(&text[start..at]);
                start = at + 1;
            },
            _ => {},
        }
    }
    members
}

/// Resolve a path or use tree against `base` and collect the crate-root names it reaches.
fn collect_roots<'a>(tree: &'a str, mut base: Vec<&'a str>, roots: &mut BTreeSet<&'a str>) {
    let mut rest = tree.trim_start();
    loop {
        let name = &rest[..rest.find(|c| !is_ident(c)).unwrap_or(rest.len())];
        rest = rest[name.len()..].trim_start();
        match name {
            "crate" => base.clear(),
            "super" => {
                base.pop();
            },
            "" if rest.starts_with('*') => base.push("*"),
            "" | "self" => {},
            _ => base.push(name),
        }
        let Some(next) = rest.strip_prefix("::") else {
            break;
        };
        rest = next.trim_start();
        if let Some(group) = rest.strip_prefix('{') {
            for member in group_members(group) {
                if member.trim().is_empty() {
                    continue;
                }
                collect_roots(member, base.clone(), roots);
            }
            return;
        }
    }
    roots.insert(base.first().copied().unwrap_or(CRATE_ROOT));
}

/// Every name directly under the crate root that `text`, the source of `module`, refers to.
fn named_roots<'a>(text: &'a str, module: &'a [String]) -> BTreeSet<&'a str> {
    let base: Vec<&str> = module.iter().map(String::as_str).collect();
    let mut roots = BTreeSet::new();
    for prefix in ["crate::", "super::", "self::", "crate as ", "super as "] {
        for (at, _) in text.match_indices(prefix) {
            let continues_a_path = text[..at].ends_with(|c| is_ident(c) || c == ':');
            if !continues_a_path {
                collect_roots(&text[at..], base.clone(), &mut roots);
            }
        }
    }
    roots
}

fn violations(module: &[String], text: &str, layers: Layers) -> Vec<String> {
    let top = module[0].as_str();
    let Some((_, allowed)) = layers.iter().find(|(name, _)| *name == top) else {
        return vec![format!("{top}: not listed in the layer table")];
    };
    named_roots(text, module)
        .into_iter()
        .filter(|name| *name != top && !allowed.contains(name))
        .map(|name| format!("{} names {name}", module.join("::")))
        .collect()
}

#[test]
fn modules_only_name_lower_layers() -> io::Result<()> {
    let mut found = Vec::new();
    for (crate_name, layers) in CRATES {
        for file in production_files(crate_name)? {
            if matches!(file.module.as_slice(), [name] if name == "lib" || name == "main") {
                continue;
            }
            for violation in violations(&file.module, &file.text, layers) {
                found.push(format!("{crate_name}: {violation}"));
            }
        }
    }
    assert!(found.is_empty(), "module layering broken: {found:#?}");
    Ok(())
}

#[test]
fn layer_tables_only_point_down() {
    for (crate_name, layers) in CRATES {
        let mut lower = BTreeSet::new();
        for (module, allowed) in *layers {
            for name in *allowed {
                assert!(
                    lower.contains(name),
                    "{crate_name}: {module} may name {name}, which is not listed below it"
                );
            }
            assert!(
                lower.insert(module),
                "{crate_name}: {module} is listed twice"
            );
        }
    }
}

#[test]
fn production_files_stay_within_the_size_cap() -> io::Result<()> {
    let mut oversized = Vec::new();
    for (crate_name, _) in CRATES {
        for file in production_files(crate_name)? {
            let lines = file.text.lines().count();
            if lines > MAX_FILE_LINES {
                oversized.push(format!("{} has {lines} lines", file.path.display()));
            }
        }
    }
    assert!(
        oversized.is_empty(),
        "files over {MAX_FILE_LINES} lines: {oversized:#?}"
    );
    Ok(())
}

const SAMPLE: Layers = &[("low", &[]), ("mid", &["low"]), ("high", &["low", "mid"])];

fn sample_violations(module: &str, text: &str) -> Vec<String> {
    let module: Vec<String> = module.split("::").map(String::from).collect();
    violations(&module, text, SAMPLE)
}

#[test]
fn the_check_accepts_lower_and_own_modules() {
    for (case, module, text) in [
        ("lower layer", "mid", "use crate::low::A;"),
        ("own module", "mid::child", "use super::B;"),
        ("own child", "mid", "use self::child::C;"),
        (
            "own parent under an alias",
            "mid::child",
            "use super as mid;",
        ),
        ("longer word", "mid", "use my_crate::high::A;"),
        ("trailing comma", "mid", "use crate::{low::A,};"),
    ] {
        assert_eq!(sample_violations(module, text), [""; 0], "{case}");
    }
}

#[test]
fn the_check_sees_every_way_to_name_a_higher_module() {
    let lines = "use crate::{\n    low::{\n        A,\n        B,\n    },\n    high::C,\n};";
    for (case, module, text, named) in [
        ("direct", "mid", "use crate::high::A;", "high"),
        ("inline path", "mid", "fn f(_: &crate::high::A) {}", "high"),
        ("top-level super", "mid", "use super::high::A;", "high"),
        (
            "super chain",
            "mid::child",
            "use super::super::high::A;",
            "high",
        ),
        (
            "nested group",
            "mid",
            "use crate::{low::{A}, high::B};",
            "high",
        ),
        ("group over several lines", "mid", lines, "high"),
        ("glob", "mid", "use crate::*;", "*"),
        ("root facade", "mid", "use crate::Facade;", "Facade"),
        ("aliased crate", "mid", "use crate as root;", CRATE_ROOT),
        ("aliased parent", "mid", "use super as root;", CRATE_ROOT),
        (
            "alias in a group",
            "mid",
            "use crate::{self as root};",
            CRATE_ROOT,
        ),
    ] {
        let expected = [format!("{module} names {named}")];
        assert_eq!(sample_violations(module, text), expected, "{case}");
    }
}

#[test]
fn the_check_rejects_a_module_missing_from_the_table() {
    let expected = ["new: not listed in the layer table"];
    assert_eq!(sample_violations("new", ""), expected);
}
