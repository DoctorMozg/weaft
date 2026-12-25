//! Tag delimiter helpers shared by the block iterator and its recovery index.

#[derive(Clone, Copy)]
pub(super) enum TagEnd {
    Closed(usize, usize),
    Resume(usize),
}

pub(super) fn tag_body(source: &str, start: usize) -> usize {
    let after = start + 2;
    after + usize::from(source[after..].starts_with(['-', '+']))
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
