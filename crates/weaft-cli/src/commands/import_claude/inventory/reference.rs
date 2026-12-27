//! Compare the same literal spelling in the source tree and the planned Claude output.

mod candidates;
mod inline_links;

use self::candidates::{Candidate, Context, candidates};
use super::{Reference, ReferenceStatus};
use crate::paths::filesystem_member_path;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Compare recognized local path spellings without evaluating scripts or substitutions.
pub(in super::super) fn references(
    source: &Path,
    destination: &Path,
    text: &str,
    destinations: &BTreeMap<PathBuf, PathBuf>,
) -> Vec<Reference> {
    let mut seen = BTreeSet::new();
    candidates(source, text)
        .into_iter()
        .filter(|candidate| seen.insert((candidate.literal.clone(), candidate.context)))
        .map(|candidate| check(source, destination, candidate, destinations))
        .collect()
}

#[derive(Serialize)]
pub(in super::super) struct ReadmeLinkRewrite {
    from: String,
    to: String,
}

pub(in super::super) fn rewrite_readme_links(
    text: &str,
    skills: &BTreeMap<&Path, &Path>,
) -> (Vec<u8>, Vec<ReadmeLinkRewrite>) {
    let mut output = Vec::new();
    let mut rewrites = Vec::new();
    let mut cursor = 0;
    for span in inline_links::spans(text) {
        let original = &text[span.clone()];
        let suffix = original.find(['?', '#']).unwrap_or(original.len());
        let Some(path) = local_skill_path(&original[..suffix]) else {
            continue;
        };
        let Some(actual) = skills
            .get(path.as_path())
            .copied()
            .filter(|actual| *actual != path)
        else {
            continue;
        };
        let rewritten = format!(
            "./{}{}",
            filesystem_member_path(actual),
            &original[suffix..]
        );
        output.extend_from_slice(&text.as_bytes()[cursor..span.start]);
        output.extend_from_slice(rewritten.as_bytes());
        rewrites.push(ReadmeLinkRewrite {
            from: original.to_owned(),
            to: rewritten,
        });
        cursor = span.end;
    }
    if !rewrites.is_empty() {
        output.extend_from_slice(&text.as_bytes()[cursor..]);
    }
    (output, rewrites)
}

fn local_skill_path(path: &str) -> Option<PathBuf> {
    if path.starts_with('/') || path.contains(['<', '>', '&']) || dynamic(path) {
        return None;
    }
    let decoded = decode_link(path)?;
    let normalized = normalize(Path::new(""), Path::new(&decoded))?;
    normalized
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
        .then_some(normalized)
}

fn check(
    source: &Path,
    destination: &Path,
    candidate: Candidate,
    destinations: &BTreeMap<PathBuf, PathBuf>,
) -> Reference {
    let mut reference = Reference {
        source: source.to_path_buf(),
        destination: destination.to_path_buf(),
        literal: candidate.literal,
        source_target: None,
        expected_output: None,
        actual_output: None,
        status: ReferenceStatus::Dynamic,
    };
    let Some((source_base, output_base, relative)) = path_bases(
        source,
        destination,
        &reference.literal,
        candidate.context,
        destinations,
    ) else {
        return reference;
    };
    let decoded;
    let relative = if candidate.context == Context::Link {
        let path = relative.split(['#', '?']).next().unwrap_or_default();
        if dynamic(path) {
            return reference;
        }
        decoded = decode_link(path);
        let Some(ref path) = decoded else {
            return reference;
        };
        path.as_str()
    } else if dynamic(relative) {
        return reference;
    } else {
        relative
    };
    if relative.is_empty() {
        return reference;
    }
    reference.source_target = normalize(source_base, Path::new(relative));
    reference.expected_output = normalize(output_base, Path::new(relative));
    if let Some(target) = &reference.source_target {
        reference.actual_output = mapped_path(target, destinations);
    }
    reference.status = match (
        &reference.source_target,
        &reference.expected_output,
        &reference.actual_output,
    ) {
        (None, _, _) | (_, None, _) => ReferenceStatus::Escapes,
        (_, _, None) => ReferenceStatus::Missing,
        (_, Some(expected), Some(actual)) if expected == actual => ReferenceStatus::Verified,
        _ => ReferenceStatus::Relocated,
    };
    reference
}

fn path_bases<'a>(
    source: &'a Path,
    destination: &'a Path,
    literal: &'a str,
    context: Context,
    destinations: &'a BTreeMap<PathBuf, PathBuf>,
) -> Option<(&'a Path, &'a Path, &'a str)> {
    let empty = Path::new("");
    if let Some(relative) = literal.strip_prefix("${CLAUDE_PLUGIN_ROOT}/") {
        return Some((empty, empty, relative));
    }
    if let Some(relative) = literal.strip_prefix("${CLAUDE_SKILL_DIR}/") {
        if destination
            .file_name()
            .is_some_and(|name| name == "SKILL.md")
        {
            return Some((source.parent()?, destination.parent()?, relative));
        }
        for ancestor in source.ancestors().skip(1) {
            if let Some(mapped) = destinations.get(&ancestor.join("SKILL.md")) {
                return Some((ancestor, mapped.parent()?, relative));
            }
        }
        return None;
    }
    if context == Context::Runtime {
        return None;
    }
    Some((source.parent()?, destination.parent()?, literal))
}

fn dynamic(path: &str) -> bool {
    path.starts_with('~')
        || path.contains(['$', '*', '?', '{', '}', '[', ']', '\\'])
        || path.split('/').any(|part| part == "...")
}

fn normalize(base: &Path, relative: &Path) -> Option<PathBuf> {
    let mut result = base.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(part) => result.push(part),
            Component::CurDir => {},
            Component::ParentDir if result.pop() => {},
            _ => return None,
        }
    }
    Some(result)
}

fn mapped_path(path: &Path, destinations: &BTreeMap<PathBuf, PathBuf>) -> Option<PathBuf> {
    if let Some(target) = destinations.get(path) {
        return Some(target.clone());
    }
    // A directory is present where at least one mapped descendant retains its relative path.
    let mut roots = destinations
        .range(path.to_path_buf()..)
        .take_while(|(source, _)| source.starts_with(path))
        .filter_map(|(source, output)| {
            let suffix = source.strip_prefix(path).ok()?;
            if !output.ends_with(suffix) {
                return None;
            }
            output.ancestors().nth(suffix.components().count())
        });
    let first = roots.next()?;
    roots
        .all(|other| other == first)
        .then(|| first.to_path_buf())
}

fn decode_link(path: &str) -> Option<String> {
    let mut decoded = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            decoded.push(u8::try_from(high * 16 + low).ok()?);
        } else {
            decoded.push(byte);
        }
    }
    let path = String::from_utf8(decoded).ok()?;
    (!path.contains(['\\', ':', '\0'])).then_some(path)
}
