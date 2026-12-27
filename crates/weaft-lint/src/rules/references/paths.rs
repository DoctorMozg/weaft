//! Extraction of path-like references from prose and links.

use crate::markdown::blocks::ProseLine;
use crate::markdown::inline::{code_spans, inline_text, quote_spans};
use std::collections::BTreeSet;

pub(crate) const ROOT_MARKERS: &[(&str, ReferenceRoot)] = &[
    ("${CLAUDE_SKILL_DIR}/", ReferenceRoot::Skill),
    ("<SKILL_DIR>/", ReferenceRoot::Skill),
    ("${CLAUDE_PLUGIN_ROOT}/", ReferenceRoot::Plugin),
    ("<PLUGIN_ROOT>/", ReferenceRoot::Plugin),
    ("${CLAUDE_PROJECT_DIR}/", ReferenceRoot::Project),
    ("<PROJECT_ROOT>/", ReferenceRoot::Project),
];

#[derive(Clone, Copy)]
pub(crate) enum ReferenceRoot {
    Skill,
    Plugin,
    Project,
}

pub(super) fn rooted(path: &str) -> Option<(&'static str, ReferenceRoot, &str)> {
    ROOT_MARKERS
        .iter()
        .find_map(|&(prefix, root)| path.strip_prefix(prefix).map(|path| (prefix, root, path)))
}

fn path_without_suffix(path: &str) -> &str {
    path.split_once(['#', '?']).map_or(path, |(path, _)| path)
}

pub(crate) fn has_elision(path: &str) -> bool {
    path.contains("...")
        && path_without_suffix(path)
            .split('/')
            .any(|segment| segment == "...")
}

pub(crate) fn concrete_path(path: &str) -> Option<String> {
    let path = path_without_suffix(path);
    if path.is_empty()
        || path.starts_with(['/', '~', '#'])
        || path.contains([':', '<', '>', '{', '}', '*', '$', '\\', '&'])
    {
        return None;
    }
    let mut decoded = Vec::with_capacity(path.len());
    let mut remaining = path.as_bytes();
    while let [first, rest @ ..] = remaining {
        if *first == b'%' {
            let [high, low, tail @ ..] = rest else {
                return None;
            };
            let high = char::from(*high).to_digit(16)?;
            let low = char::from(*low).to_digit(16)?;
            decoded.push(u8::try_from(high * 16 + low).ok()?);
            remaining = tail;
        } else {
            decoded.push(*first);
            remaining = rest;
        }
    }
    let path = String::from_utf8(decoded).ok()?;
    (!path.starts_with('/') && !path.contains(['\\', ':', '\0'])).then_some(path)
}

const BARE_PATH_PUNCTUATION: [char; 7] = ['`', '\'', '"', '*', ',', '.', ';'];

fn starts_with_root_marker(path: &str) -> bool {
    ROOT_MARKERS
        .iter()
        .any(|(prefix, _)| path.starts_with(prefix))
}

/// Strips sentence punctuation, keeping a closing bracket only when the path opened it.
fn trim_path_end(mut path: &str) -> &str {
    loop {
        let trimmed = path.trim_end_matches(BARE_PATH_PUNCTUATION);
        let closes = |open: char, close: char| {
            trimmed.matches(close).count() > trimmed.matches(open).count()
        };
        let next = match trimmed.chars().next_back() {
            Some(')') if closes('(', ')') => &trimmed[..trimmed.len() - 1],
            Some(']') if closes('[', ']') => &trimmed[..trimmed.len() - 1],
            Some('!' | '?' | ':') => &trimmed[..trimmed.len() - 1],
            _ => trimmed,
        };
        if next.len() == path.len() {
            return path;
        }
        path = next;
    }
}

fn bare_rooted_path(part: &str) -> Option<&str> {
    let part = part.trim_start_matches(BARE_PATH_PUNCTUATION);
    let path = trim_path_end(part);
    let suffix = &part[path.len()..];
    // A terminal elision would otherwise look like a concrete parent path.
    let terminal_elision = path.ends_with('/')
        && suffix.starts_with("...")
        && !suffix.starts_with("....")
        && path_without_suffix(path) == path;
    (starts_with_root_marker(path) && !terminal_elision && !has_elision(path)).then_some(path)
}

fn code_elision_at(code: &str, candidate: &str) -> bool {
    let source = code.as_bytes().as_ptr_range();
    if !source.contains(&candidate.as_ptr()) {
        return false;
    }
    let offset = candidate.as_ptr().addr() - source.start.addr();
    // An elision in another whitespace-delimited argument cannot suppress this candidate.
    let path = code[offset..].split_whitespace().next().unwrap_or_default();
    has_elision(path)
}

fn quoted_rooted_paths(code: &str) -> impl Iterator<Item = (&str, &str)> {
    let separates_words =
        |ch: char| ch.is_whitespace() || matches!(ch, ';' | '|' | '&' | '(' | ')');
    quote_spans(code).into_iter().filter_map(move |range| {
        // Adjacent text may extend a quoted fragment into a larger path.
        if !code[..range.start]
            .chars()
            .next_back()
            .is_none_or(separates_words)
            || !code[range.end..].chars().next().is_none_or(separates_words)
        {
            return None;
        }
        let quoted = &code[range];
        let mut chars = quoted.chars();
        chars.next();
        chars.next_back();
        let path = chars.as_str();
        let relative = ROOT_MARKERS
            .iter()
            .find_map(|(prefix, _)| path.strip_prefix(prefix))?;
        let trailing_backslashes = path.len() - path.trim_end_matches('\\').len();
        if trailing_backslashes % 2 != 0 {
            return None;
        }
        // Only the portion used to check the file can claim its bare references.
        concrete_path(relative).map(|_| (path_without_suffix(quoted), path))
    })
}

fn in_quoted_path(quotes: &[&str], path: &str) -> bool {
    let address = path.as_ptr().addr();
    let index = quotes.partition_point(|quote| quote.as_ptr().addr() + quote.len() <= address);
    quotes
        .get(index)
        .is_some_and(|quote| quote.as_ptr().addr() <= address)
}

pub(crate) fn prose_paths(line: &str) -> Vec<&str> {
    let spans = code_spans(line);
    let may_have_elisions = line.contains("...");
    let mut found = Vec::new();
    let mut quoted_paths = Vec::new();
    for &(_, _, code) in &spans {
        let path = code.strip_prefix("./").unwrap_or(code);
        let elided = may_have_elisions && has_elision(path);
        // A span with spaces may be one path or several arguments. Keep the whole candidate.
        if (path.starts_with("references/") || starts_with_root_marker(path))
            && (!elided || path.contains(char::is_whitespace))
        {
            found.push(code);
        }
        let first_quote = quoted_paths.len();
        let mut quoted_elision = false;
        if code.contains(['\'', '"']) {
            for (quoted, path) in quoted_rooted_paths(code) {
                quoted_paths.push(quoted);
                if has_elision(path) {
                    quoted_elision = true;
                } else {
                    found.push(path);
                }
            }
        }
        let quotes = &quoted_paths[first_quote..];
        if elided || quoted_elision {
            found.extend(
                code.split_whitespace()
                    .filter_map(bare_rooted_path)
                    .filter(|path| !in_quoted_path(quotes, path)),
            );
        }
    }
    let elided_link_starts = collect_link_paths(line, &spans, &mut found);
    if !may_have_elisions && quoted_paths.is_empty() {
        found.extend(line.split_whitespace().filter_map(bare_rooted_path));
        return found;
    }
    for path in line.split_whitespace().filter_map(bare_rooted_path) {
        let address = path.as_ptr().addr();
        let offset = address - line.as_ptr().addr();
        let span = spans.partition_point(|&(_, end, _)| end <= offset);
        if spans
            .get(span)
            .is_some_and(|&(_, _, code)| code_elision_at(code, path))
            || in_quoted_path(&quoted_paths, path)
            || elided_link_starts.binary_search(&address).is_ok()
        {
            continue;
        }
        found.push(path);
    }
    found
}

pub(super) fn prose_references<'a>(
    prose: &'a [ProseLine<'_>],
) -> impl Iterator<Item = (usize, &'a str)> {
    let labels = markdown_reference_labels(prose);
    let mut seen = BTreeSet::new();
    prose.iter().flat_map(move |line| {
        let definition = link_definition(&line.text)
            .filter(|(label, _)| labels.contains(label))
            .map(|(_, path)| path)
            .filter(|path| !has_elision(path));
        let mut targets = prose_paths(&line.text);
        targets.extend(definition);
        targets.retain(|target| seen.insert(*target));
        targets.into_iter().map(|target| (line.number, target))
    })
}

fn collect_link_paths<'a>(
    line: &'a str,
    spans: &[(usize, usize, &str)],
    found: &mut Vec<&'a str>,
) -> Vec<usize> {
    let mut elided_starts = Vec::new();
    let quotations = quote_spans(line);
    for (index, _) in line.match_indices("](") {
        if quotations.iter().any(|quote| quote.contains(&index))
            || spans
                .iter()
                .any(|(start, end, _)| (*start..*end).contains(&index))
            || !line[..index].contains('[')
        {
            continue;
        }
        let tail = line[index + 2..].trim_start();
        if let Some(target) = link_destination(tail) {
            if has_elision(target) {
                elided_starts.push(target.as_ptr().addr());
            } else {
                found.push(target);
            }
        }
    }
    elided_starts
}

pub(crate) fn link_definition(line: &str) -> Option<(String, &str)> {
    let (label, destination) = line.trim_start().strip_prefix('[')?.split_once("]:")?;
    let destination = destination.trim_start();
    if label.is_empty() || label.contains(['[', ']']) || destination.is_empty() {
        return None;
    }
    let path = if let Some(angle) = destination.strip_prefix('<') {
        angle.split_once('>')?.0
    } else {
        destination.split_whitespace().next()?
    };
    Some((reference_label(label), path))
}

fn reference_label(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(crate) fn markdown_reference_labels(lines: &[ProseLine<'_>]) -> BTreeSet<String> {
    let mut labels = BTreeSet::new();
    for line in lines {
        let text = inline_text(&line.text, false);
        if link_definition(&text).is_some() {
            continue;
        }
        let mut tail = text.as_str();
        while let Some((before, part)) = tail.split_once('[') {
            let Some((label, after)) = part.split_once(']') else {
                break;
            };
            tail = after;
            if before.ends_with('\\')
                || label.is_empty()
                || label.contains('[')
                || after.starts_with('(')
            {
                continue;
            }
            if let Some((target, remaining)) = after
                .strip_prefix('[')
                .and_then(|next| next.split_once(']'))
            {
                labels.insert(reference_label(if target.is_empty() {
                    label
                } else {
                    target
                }));
                tail = remaining;
            } else {
                labels.insert(reference_label(label));
            }
        }
    }
    labels
}

fn link_destination(text: &str) -> Option<&str> {
    if let Some(angle) = text.strip_prefix('<') {
        if !ROOT_MARKERS
            .iter()
            .any(|(prefix, _)| text.starts_with(prefix))
        {
            let (target, tail) = angle.split_once('>')?;
            return (tail.contains(')') && !target.contains('<')).then_some(target);
        }
    }
    let mut depth = 0;
    for (index, character) in text.char_indices() {
        match character {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(&text[..index]),
            ')' => depth -= 1,
            c if c.is_whitespace() && depth == 0 => {
                let tail = text[index..].trim_start();
                return (tail.starts_with(['"', '\'']) && tail.contains(')'))
                    .then_some(&text[..index]);
            },
            _ => {},
        }
    }
    None
}
