use super::recovery::RecoveryIndex;
use std::ops::Range;

pub(crate) struct Blocks<'a> {
    source: &'a str,
    cursor: usize,
    recover_inventory: bool,
    variables: bool,
    recovery: Option<RecoveryIndex>,
}

impl<'a> Blocks<'a> {
    pub(super) fn new(source: &'a str) -> Self {
        Self {
            source,
            cursor: 0,
            recover_inventory: false,
            variables: false,
            recovery: None,
        }
    }

    /// Also yield `{{ … }}` tags.
    pub(crate) fn with_variables(source: &'a str) -> Self {
        Self {
            variables: true,
            ..Self::new(source)
        }
    }

    pub(crate) fn for_inventory(source: &'a str) -> Self {
        Self {
            recover_inventory: true,
            ..Self::new(source)
        }
    }
}

impl Iterator for Blocks<'_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Self::Item> {
        while let Some(offset) = self.source[self.cursor..].find('{') {
            let start = self.cursor + offset;
            self.cursor = start + 1;
            let tail = &self.source[self.cursor..];
            if let Some(comment) = tail.strip_prefix('#') {
                self.cursor += 1 + comment.find("#}")? + 2;
            } else if tail.starts_with('%') || tail.starts_with('{') {
                let variable = tail.starts_with('{');
                let body = tag_body(self.source, start);
                let mut framing = match &self.recovery {
                    Some(index) => index.tag_end(start),
                    None => tag_end(self.source, body, variable),
                };
                if self.recover_inventory && !matches!(framing, Some(TagEnd::Closed(..))) {
                    let limit = match framing {
                        Some(TagEnd::Resume(at)) => at,
                        _ => self.source.len(),
                    };
                    let index = self
                        .recovery
                        .get_or_insert_with(|| RecoveryIndex::new(self.source));
                    if let Some(at) = index.resume(self.source, body, limit) {
                        framing = Some(TagEnd::Resume(at));
                    }
                }
                let (end, after) = match framing? {
                    TagEnd::Closed(end, after) => (end, after),
                    TagEnd::Resume(next) => {
                        self.cursor = next;
                        continue;
                    },
                };
                self.cursor = after;
                if variable && self.variables {
                    return Some(body..end);
                }
                if !variable {
                    let statement = &self.source[body..end];
                    if is_raw_tag(statement) {
                        self.cursor = raw_end(self.source, after)?;
                    } else {
                        return Some(body..end);
                    }
                }
            }
        }
        None
    }
}

fn is_raw_tag(statement: &str) -> bool {
    statement.trim_matches(|ch: char| ch.is_ascii_whitespace()) == "raw"
}

pub(super) fn tag_body(source: &str, start: usize) -> usize {
    let after = start + 2;
    after + usize::from(source[after..].starts_with(['-', '+']))
}

fn raw_end(source: &str, from: usize) -> Option<usize> {
    for (offset, _) in source[from..].match_indices("{%") {
        if let Some(after) = raw_closer(&source[from + offset + 2..]) {
            return Some(source.len() - after.len());
        }
    }
    None
}

pub(super) fn raw_closer(tail: &str) -> Option<&str> {
    let tail = tail.strip_prefix(['-', '+']).unwrap_or(tail);
    let tail = tail.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
    let rest = tail.strip_prefix("endraw")?;
    let rest = rest.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
    rest.strip_prefix(['-', '+'])
        .unwrap_or(rest)
        .strip_prefix("%}")
}

#[derive(Clone, Copy)]
pub(super) enum TagEnd {
    Closed(usize, usize),
    Resume(usize),
}

fn tag_end(source: &str, start: usize, variable: bool) -> Option<TagEnd> {
    let bytes = source.as_bytes();
    let closing = if variable { b"}}" } else { b"%}" };
    let mut depth = 0isize;
    let mut cursor = start;
    while let Some(&ch) = bytes.get(cursor) {
        if depth == 0 {
            if bytes[cursor..].starts_with(closing) {
                return Some(TagEnd::Closed(cursor, cursor + 2));
            }
            if matches!(ch, b'-' | b'+') && bytes[cursor + 1..].starts_with(closing) {
                return Some(TagEnd::Closed(cursor, cursor + 3));
            }
        }
        if bytes[cursor..].starts_with(b"{%") {
            // A statement cannot start inside an expression outside quotes.
            return Some(TagEnd::Resume(cursor));
        }
        match ch {
            b'\'' | b'"' => {
                let Some(end) = quoted_end(bytes, cursor) else {
                    // A malformed omitted body can still declare later include targets.
                    return Some(TagEnd::Resume(cursor + 1));
                };
                cursor = end;
                continue;
            },
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {},
        }
        cursor += 1;
    }
    None
}

pub(crate) fn quoted_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut cursor = start + 1;
    while let Some(&ch) = bytes.get(cursor) {
        if ch == bytes[start] {
            return Some(cursor + 1);
        }
        cursor += if ch == b'\\' { 2 } else { 1 };
    }
    None
}
