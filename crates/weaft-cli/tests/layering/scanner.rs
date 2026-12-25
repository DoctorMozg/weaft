//! A small Rust source scanner that finds the crate paths a file names.

use std::collections::BTreeSet;

use crate::tables::Layers;

/// Reported when a path stops at the crate root or a nested table's parent module, since an
/// alias of either can reach any module below it.
pub(crate) const CRATE_ROOT: &str = "the crate root";
pub(crate) const PARENT: &str = "the parent module";

/// What Rust treats as space between tokens. It isn't `char::is_whitespace`: Rust also accepts the
/// two direction marks.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t'..='\r' | ' ' | '\u{85}' | '\u{200E}' | '\u{200F}' | '\u{2028}' | '\u{2029}'
    )
}

/// Non-ASCII characters count unless they are spaces: Rust names may hold combining marks.
pub(crate) fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || !(c.is_ascii() || is_space(c))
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
pub(crate) fn code_only(text: &str) -> String {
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
    let mut rest = text.trim_start_matches(is_space);
    while let Some(len) = comment_len(rest) {
        rest = rest[len..].trim_start_matches(is_space);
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
pub(crate) fn inline_modules(text: &str) -> Vec<String> {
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
/// Comments and strings count too: skipping a misread literal could hide a real import.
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

pub(crate) fn violations(
    module: &[String],
    text: &str,
    parent: &[&str],
    layers: Layers,
) -> Vec<String> {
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
