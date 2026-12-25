//! Keep each crate's modules layered and its production files small.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::{fs, io};

const MAX_FILE_LINES: usize = 400;

/// Test helpers that don't carry the `_tests.rs` suffix.
const TEST_HELPERS: [&str; 2] = ["fixtures.rs", "test_support.rs"];

/// Reported when a path stops at the crate root or a nested table's parent module, since an
/// alias of either can reach any module below it.
const CRATE_ROOT: &str = "the crate root";
const PARENT: &str = "the parent module";

/// A module with the modules it may name, lowest layer first.
type Layers = &'static [(&'static str, &'static [&'static str])];

/// Every crate's modules are layered (SGO-218); a new crate joins this table with its own layers.
const CRATES: &[(&str, Layers)] = &[
    ("weaft-hosts", HOSTS),
    ("weaft-core", CORE),
    ("weaft-targets", TARGETS),
    ("weaft-lint", LINT),
    ("weaft-cli", CLI),
];

/// Modules big enough to need layers of their own, by crate and path.
const NESTED: &[(&str, &[&str], Layers)] = &[
    ("weaft-cli", &["compile"], COMPILE),
    ("weaft-cli", &["compile", "stage"], STAGE),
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

const CORE: Layers = &[
    ("diag", &[]),
    ("fs", &["diag"]),
    ("source_text", &["diag"]),
    ("variants", &["diag", "fs"]),
    ("fragments", &["diag", "fs", "variants"]),
    ("ir", &["diag", "fs", "variants"]),
    ("params", &["diag", "ir"]),
    ("hooks", &["diag", "fs", "ir"]),
    ("pipeline", &["diag", "ir", "params"]),
    (
        "template_imports",
        &["diag", "ir", "source_text", "variants"],
    ),
    ("profiles", &["ir", "pipeline"]),
    ("source", &["diag", "fs", "hooks", "ir", "source_text"]),
    (
        "shared_resources",
        &["diag", "fs", "ir", "source", "variants"],
    ),
    (
        "plugin",
        &[
            "diag",
            "fs",
            "hooks",
            "ir",
            "shared_resources",
            "source",
            "source_text",
            "variants",
        ],
    ),
    (
        "companions",
        &[
            "diag",
            "fragments",
            "fs",
            "ir",
            "plugin",
            "shared_resources",
            "source_text",
            "template_imports",
            "variants",
        ],
    ),
    (
        "parse",
        &[
            "diag",
            "fs",
            "hooks",
            "ir",
            "plugin",
            "source",
            "source_text",
            "template_imports",
        ],
    ),
    (
        "render",
        &[
            "companions",
            "diag",
            "fragments",
            "fs",
            "ir",
            "params",
            "pipeline",
            "profiles",
            "source_text",
            "template_imports",
            "variants",
        ],
    ),
    (
        "lint",
        &[
            "companions",
            "diag",
            "fragments",
            "fs",
            "ir",
            "params",
            "pipeline",
            "plugin",
            "profiles",
            "render",
            "source_text",
            "template_imports",
            "variants",
        ],
    ),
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
    ("claude_code", &["emitted", "package", "target"]),
    ("cursor", &["emitted", "package", "target"]),
    ("codex", &["emitted", "package", "target"]),
    (
        "antigravity",
        &["emitted", "package", "restrictions", "target"],
    ),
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

/// `main.rs` declares these modules and is skipped by the check.
const CLI: Layers = &[
    ("paths", &[]),
    ("diagnostics", &[]),
    ("target_selection", &[]),
    ("output", &["paths"]),
    ("compile", &["output", "paths"]),
    ("preflight", &["compile", "diagnostics"]),
    (
        "commands",
        &[
            "compile",
            "diagnostics",
            "output",
            "paths",
            "preflight",
            "target_selection",
        ],
    ),
];

const COMPILE: Layers = &[
    ("fence", &[]),
    ("hook_publish", &[]),
    ("logical_duplicates", &[]),
    ("plugin_filter", &[]),
    ("site", &[]),
    ("withhold", &[]),
    ("findings", &["plugin_filter"]),
    ("merge", &["fence"]),
    ("output", &["merge", "withhold"]),
    ("input", &["findings", "plugin_filter"]),
    ("mode", &["input"]),
    ("locations", &["output"]),
    ("name_findings", &["findings", "input"]),
    ("claims", &["output"]),
    ("gate", &["claims", "output"]),
    ("package", &["findings", "input", "merge", "output"]),
    ("hook_outputs", &["output", "plugin_filter"]),
    ("unread_routes", &["hook_publish", "plugin_filter"]),
    (
        "finish",
        &[
            "findings",
            "gate",
            "merge",
            "output",
            "plugin_filter",
            "withhold",
        ],
    ),
    ("state", &["findings", "merge", "output", "plugin_filter"]),
    (
        "preselect",
        &["findings", "input", "name_findings", "state"],
    ),
    (
        "stage",
        &[
            "findings",
            "hook_publish",
            "input",
            "locations",
            "mode",
            "output",
            "plugin_filter",
            "site",
            "state",
        ],
    ),
    (
        "host_build",
        &[
            "findings",
            "finish",
            "input",
            "mode",
            "output",
            "package",
            "plugin_filter",
            "preselect",
            "stage",
            "state",
        ],
    ),
    (
        "units",
        &[
            "findings",
            "host_build",
            "input",
            "mode",
            "name_findings",
            "output",
            "preselect",
            "site",
            "stage",
            "state",
        ],
    ),
    (
        "token_inventory",
        &[
            "gate",
            "host_build",
            "input",
            "mode",
            "output",
            "package",
            "site",
            "stage",
            "state",
            "units",
        ],
    ),
    (
        "driver",
        &[
            "host_build",
            "input",
            "merge",
            "mode",
            "name_findings",
            "output",
            "units",
        ],
    ),
];

const STAGE: Layers = &[
    ("intake", &[]),
    ("hooks", &[]),
    ("render", &[]),
    ("roles", &["render"]),
    ("companions", &["render", "roles"]),
    ("plugin_files", &["companions"]),
];

struct SourceFile {
    path: PathBuf,
    /// The module path below the crate root, such as `["capability", "hosts"]`.
    module: Vec<String>,
    text: String,
}

fn is_test_file(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.ends_with("_tests.rs") || TEST_HELPERS.contains(&name))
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
            } else if path.extension() == Some(OsStr::new("rs")) && !is_test_file(&path) {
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

/// Non-ASCII characters count unless they are spaces: Rust names may hold combining marks.
fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || !(c.is_ascii() || c.is_whitespace())
}

fn leading_ident(text: &str) -> &str {
    &text[..text.find(|c| !is_ident(c)).unwrap_or(text.len())]
}

/// The length of the comment `text` opens with; block comments nest.
fn comment_len(text: &str) -> Option<usize> {
    if text.starts_with("//") {
        return Some(text.find('\n').unwrap_or(text.len()));
    }
    if !text.starts_with("/*") {
        return None;
    }
    let (mut depth, mut at) = (0, 0);
    while let Some(offset) = text[at..].find(['/', '*']) {
        at += offset;
        if text[at..].starts_with("/*") {
            depth += 1;
            at += 2;
        } else if text[at..].starts_with("*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return Some(at);
            }
        } else {
            at += 1;
        }
    }
    Some(text.len())
}

/// The length of the string, raw string or character literal `text` opens with.
fn literal_len(text: &str) -> Option<usize> {
    let body = text.trim_start_matches(['b', 'c']);
    if let Some(raw) = body.strip_prefix('r') {
        let quote = raw.trim_start_matches('#');
        let hashes = raw.len() - quote.len();
        let inner = quote.strip_prefix('"')?;
        let close = format!("\"{}", "#".repeat(hashes));
        let end = inner
            .find(&close)
            .map_or(inner.len(), |at| at + close.len());
        return Some(text.len() - inner.len() + end);
    }
    let quote = body.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let inner = &body[1..];
    // A lifetime opens with the same quote as a character and never closes it.
    let is_char = inner.starts_with('\\') || inner.chars().nth(1) == Some('\'');
    if quote == '\'' && !is_char {
        return None;
    }
    let mut escaped = false;
    let end = inner.find(|c| {
        let closes = c == quote && !escaped;
        escaped = c == '\\' && !escaped;
        closes
    });
    Some(text.len() - inner.len() + end.map_or(inner.len(), |at| at + 1))
}

/// `text` with a space in place of every comment and literal.
fn code_only(text: &str) -> String {
    let mut code = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let len = if let Some(len) = comment_len(rest).or_else(|| literal_len(rest)) {
            code.push(' ');
            len
        } else {
            let len = leading_ident(rest).len().max(c.len_utf8());
            code.push_str(&rest[..len]);
            len
        };
        rest = &rest[len..];
    }
    code
}

/// Skip the whitespace and comments Rust allows between two tokens.
fn skip_trivia(text: &str) -> &str {
    let mut rest = text.trim_start();
    while let Some(len) = comment_len(rest) {
        rest = rest[len..].trim_start();
    }
    rest
}

/// Whether `text` opens with a path or an alias that can leave the current module.
fn starts_a_path(text: &str) -> bool {
    let name = leading_ident(text);
    let next = skip_trivia(&text[name.len()..]);
    match name {
        // `extern crate self as root` renames the crate root.
        "crate" => next.starts_with("::") || matches!(leading_ident(next), "as" | "self"),
        "super" => next.starts_with("::") || leading_ident(next) == "as",
        "self" => next.starts_with("::"),
        _ => false,
    }
}

/// The members of a `{a, b::{c, d}}` group, given the text after its opening brace.
fn group_members(text: &str) -> Vec<&str> {
    let mut members = Vec::new();
    let (mut depth, mut start, mut at) = (0, 0, 0);
    while let Some(c) = text[at..].chars().next() {
        if let Some(len) = comment_len(&text[at..]) {
            at += len;
            continue;
        }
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
        at += c.len_utf8();
    }
    members
}

/// Resolve a path or use tree against `base` and collect the paths from the crate root it names.
fn collect_paths<'a>(tree: &'a str, mut base: Vec<&'a str>, paths: &mut BTreeSet<Vec<&'a str>>) {
    let mut rest = skip_trivia(tree);
    loop {
        let name = leading_ident(rest);
        rest = skip_trivia(&rest[name.len()..]);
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
        rest = skip_trivia(next);
        if let Some(group) = rest.strip_prefix('{') {
            for member in group_members(group) {
                if skip_trivia(member).is_empty() {
                    continue;
                }
                collect_paths(member, base.clone(), paths);
            }
            return;
        }
    }
    paths.insert(base);
}

/// What follows `word` and any trivia, if `text` opens with that word or symbol.
fn after<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(word)?;
    let cut_short = word.ends_with(is_ident) && rest.starts_with(is_ident);
    (!cut_short).then(|| skip_trivia(rest))
}

/// Where the paths of `pub(in …)` start: they name a scope, not a dependency.
fn visibility_scopes(text: &str) -> BTreeSet<usize> {
    text.match_indices("pub")
        .filter(|(at, _)| !text[..*at].ends_with(is_ident))
        .filter_map(|(at, _)| after(after(after(&text[at..], "pub")?, "(")?, "in"))
        .map(|path| text.len() - path.len())
        .collect()
}

/// The modules `text` declares with a body instead of a file.
fn inline_modules(text: &str) -> Vec<String> {
    let code = code_only(text);
    code.match_indices("mod")
        .filter(|(at, _)| !code[..*at].ends_with(is_ident) && !code[..*at].ends_with("r#"))
        .filter_map(|(at, _)| after(&code[at..], "mod"))
        .filter_map(|declared| {
            let declared = declared.strip_prefix("r#").unwrap_or(declared);
            let name = leading_ident(declared);
            let opens = skip_trivia(&declared[name.len()..]).starts_with('{');
            (opens && !name.is_empty()).then(|| name.to_owned())
        })
        .collect()
}

/// Every path from the crate root that `text`, the source of `module`, refers to.
fn named_paths<'a>(text: &'a str, module: &'a [String]) -> BTreeSet<Vec<&'a str>> {
    let base: Vec<&str> = module.iter().map(String::as_str).collect();
    let scopes = visibility_scopes(text);
    let mut paths = BTreeSet::new();
    for keyword in ["crate", "super", "self"] {
        for (at, _) in text.match_indices(keyword) {
            let continues_a_path = text[..at].ends_with(|c| is_ident(c) || c == ':');
            if !continues_a_path && !scopes.contains(&at) && starts_a_path(&text[at..]) {
                collect_paths(&text[at..], base.clone(), &mut paths);
            }
        }
    }
    paths
}

/// The names directly under `parent` that `text` reaches; an empty `parent` is the crate root.
fn named_children<'a>(
    text: &'a str,
    module: &'a [String],
    parent: &[&'a str],
) -> BTreeSet<&'a str> {
    let whole = if parent.is_empty() {
        CRATE_ROOT
    } else {
        PARENT
    };
    named_paths(text, module)
        .iter()
        .filter_map(|path| path.strip_prefix(parent))
        .map(|below| below.first().copied().unwrap_or(whole))
        .collect()
}

fn violations(module: &[String], text: &str, parent: &[&str], layers: Layers) -> Vec<String> {
    let own = module[parent.len()].as_str();
    let Some((_, allowed)) = layers.iter().find(|(name, _)| *name == own) else {
        return vec![format!("{own}: not listed in the layer table")];
    };
    named_children(text, module, parent)
        .into_iter()
        .filter(|name| *name != own && !allowed.contains(name))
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
            for violation in violations(&file.module, &file.text, &[], layers) {
                found.push(format!("{crate_name}: {violation}"));
            }
        }
    }
    assert!(found.is_empty(), "module layering broken: {found:#?}");
    Ok(())
}

/// These files hold rules over host facts; the facts live in `capability/hosts/` (ADR-0048).
#[test]
fn operation_and_model_rules_name_no_host() {
    const RULES: &[&str] = &[
        "weaft-hosts/src/operations.rs",
        "weaft-core/src/profiles.rs",
        "weaft-core/src/render/operations/register.rs",
    ];
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for file in RULES {
        let text = fs::read_to_string(crates.join(file)).unwrap();
        for host in weaft_hosts::capability::all() {
            let constant = host.id.replace('-', "_").to_uppercase();
            let variant = format!("{constant}_");
            assert!(
                !text.contains(&format!("\"{}\"", host.id))
                    && !code_only(&text)
                        .split(|c| !is_ident(c))
                        .any(|word| word == constant || word.starts_with(&variant)),
                "{file} names {}",
                host.id
            );
        }
    }
}

#[test]
fn nested_modules_only_name_lower_layers() -> io::Result<()> {
    let mut found = Vec::new();
    for (crate_name, parent, layers) in NESTED {
        let mut checked = BTreeSet::new();
        for file in production_files(crate_name)? {
            let below = file.module.len() > parent.len();
            if below && file.module.iter().zip(*parent).all(|(a, b)| a == b) {
                checked.insert(file.module[parent.len()].clone());
                found.extend(violations(&file.module, &file.text, parent, layers));
            }
        }
        let listed: BTreeSet<_> = layers.iter().map(|(name, _)| (*name).to_owned()).collect();
        assert_eq!(checked, listed, "modules with files under {parent:?}");
    }
    assert!(found.is_empty(), "module layering broken: {found:#?}");
    Ok(())
}

/// The checks read a file as one module, so a module inside it would escape them.
#[test]
fn production_modules_live_in_their_own_files() -> io::Result<()> {
    let mut found = Vec::new();
    for (crate_name, _) in CRATES {
        for file in production_files(crate_name)? {
            for name in inline_modules(&file.text) {
                found.push(format!("{} declares {name} inline", file.path.display()));
            }
        }
    }
    assert!(found.is_empty(), "inline modules: {found:#?}");
    Ok(())
}

#[test]
fn inline_modules_are_told_from_declarations() {
    for (text, expected) in [
        ("mod a;\npub(crate) mod b;", vec![]),
        ("pub(super) mod a { fn f() {} }", vec!["a"]),
        ("mod /* c */ a // d\n{\n}", vec!["a"]),
        ("fn modulo() {} struct Amod {}", vec![]),
        ("mod r#hidden {} mod café {}", vec!["hidden", "café"]),
        ("mod cafe\u{301} {}", vec!["cafe\u{301}"]),
        ("mod\u{2028}apart {}", vec!["apart"]),
        ("accepts! { r#mod fake {} }", vec![]),
        ("// mod a {}\n/* mod b {} */ \"mod c {}\"", vec![]),
        (
            r##"r#"" mod a {}"# b"\" mod b {}" br"\" mod c {}"##,
            vec!["c"],
        ),
        (
            r#"fn f<'a>(c: char) { c == '"' } mod a {} '\'' "mod b {}""#,
            vec!["a"],
        ),
    ] {
        assert_eq!(inline_modules(text), expected, "{text}");
    }
}

#[test]
fn layer_tables_only_point_down() {
    let nested = NESTED
        .iter()
        .map(|(_, parent, layers)| (parent[parent.len() - 1], layers));
    for (crate_name, layers) in CRATES
        .iter()
        .map(|(name, layers)| (*name, layers))
        .chain(nested)
    {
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
    violations(&module, text, &[], SAMPLE)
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
        ("cast of self", "mid", "fn f(self) -> u8 { self as u8 }"),
        ("visibility", "mid", "pub(crate) fn f() {}"),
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
        (
            "extern crate alias",
            "mid",
            "extern crate self as root;",
            CRATE_ROOT,
        ),
    ] {
        let expected = [format!("{module} names {named}")];
        assert_eq!(sample_violations(module, text), expected, "{case}");
    }
}

#[test]
fn comments_do_not_hide_a_higher_module() {
    for (case, text, named) in [
        (
            "comment before an alias",
            "use crate /* c */ as root;",
            CRATE_ROOT,
        ),
        (
            "nested comment before an alias",
            "use crate /* a /* b */ c */ as root;",
            CRATE_ROOT,
        ),
        (
            "braces in a group's comment",
            "use crate::{low::A, /* } */ high::B};",
            "high",
        ),
        (
            "comments inside a path",
            "use crate // c\n    :: /* c */ high::A;",
            "high",
        ),
    ] {
        let expected = [format!("mid names {named}")];
        assert_eq!(sample_violations("mid", text), expected, "{case}");
    }
}

#[test]
fn the_check_rejects_a_module_missing_from_the_table() {
    let expected = ["new: not listed in the layer table"];
    assert_eq!(sample_violations("new", ""), expected);
}

#[test]
fn a_nested_table_checks_names_below_its_parent() {
    for (case, text, named) in [
        ("sibling by super", "use super::high::A;", Some("high")),
        (
            "sibling by crate",
            "use crate::outer::high::A;",
            Some("high"),
        ),
        ("aliased parent", "use super as outer;", Some(PARENT)),
        ("lower sibling", "use super::low::A;", None),
        ("visibility", "pub(in crate::outer) fn f() {}", None),
        (
            "visibility with trivia",
            "pub ( in /* scope */\n crate::outer) fn f() {}",
            None,
        ),
        (
            "import behind a visibility",
            "pub(in crate::outer) use super::high::A;",
            Some("high"),
        ),
        ("outside the parent", "use crate::high::A;", None),
    ] {
        let module = ["outer", "mid"].map(String::from);
        let expected: Vec<String> = named
            .map(|name| format!("outer::mid names {name}"))
            .into_iter()
            .collect();
        assert_eq!(
            violations(&module, text, &["outer"], SAMPLE),
            expected,
            "{case}"
        );
    }
}
