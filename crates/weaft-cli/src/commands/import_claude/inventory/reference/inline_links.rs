//! Find destination spans for simple inline Markdown links.

use std::ops::Range;

pub(super) fn spans(text: &str) -> Vec<Range<usize>> {
    let mut scanner = Context::default();
    let mut links = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        if scanner.scan_block(content) {
            scanner.scan_line(content, offset, &mut links);
        }
        offset += line.len();
    }
    links
}

#[derive(Default)]
struct Context {
    fence: Option<(u8, usize)>,
    html: Option<&'static str>,
    comment: bool,
    code: usize,
}

impl Context {
    fn scan_block(&mut self, line: &str) -> bool {
        let trimmed = line.trim_start_matches(' ');
        if let Some(end) = self.html {
            if if end.is_empty() {
                trimmed.is_empty()
            } else {
                trimmed.to_ascii_lowercase().contains(end)
            } {
                self.html = None;
            }
            return false;
        }
        if self.comment {
            return true;
        }
        let content = container_content(trimmed);
        let marker = content.as_bytes().first().copied();
        let fence = marker.filter(|ch| matches!(ch, b'`' | b'~')).map(|ch| {
            let count = content.bytes().take_while(|byte| *byte == ch).count();
            (ch, count, &content[count..])
        });
        if let Some((ch, count)) = self.fence {
            if fence.is_some_and(|(next, len, tail)| {
                next == ch && len >= count && tail.trim().is_empty()
            }) {
                self.fence = None;
            }
            return false;
        }
        if line.len() - trimmed.len() >= 4 || trimmed.starts_with('\t') {
            return false;
        }
        if let Some((ch, count, _)) = fence.filter(|(_, count, _)| *count >= 3) {
            self.code = 0;
            self.fence = Some((ch, count));
            return false;
        }
        if content.is_empty() {
            self.code = 0;
        }
        if content.starts_with('<') && !content.starts_with("<!--") {
            let lower = content.to_ascii_lowercase();
            let end = html_block_end(&lower);
            if end.is_empty() || !lower.contains(end) {
                self.html = Some(end);
            }
            return false;
        }
        true
    }

    fn scan_line(&mut self, line: &str, offset: usize, links: &mut Vec<Range<usize>>) {
        let bytes = line.as_bytes();
        let mut cursor = 0;
        let mut label = None;
        while cursor < bytes.len() {
            if let Some(end) = self.after_ignored(line, cursor) {
                cursor = end;
                continue;
            }
            match bytes[cursor] {
                b'!' if bytes.get(cursor + 1) == Some(&b'[') => {
                    label = Some((cursor + 1, true));
                    cursor += 2;
                    continue;
                },
                b'[' => label = Some((cursor, false)),
                b']' => {
                    if let Some((_, image)) = label.take().filter(|(start, _)| {
                        *start + 1 < cursor && bytes.get(cursor + 1) == Some(&b'(')
                    }) {
                        let Some((destination, end)) = link(line, cursor + 2) else {
                            cursor += 1;
                            continue;
                        };
                        if !image {
                            links.push((offset + destination.start)..(offset + destination.end));
                        }
                        cursor = end;
                        continue;
                    }
                },
                _ => {},
            }
            cursor += 1;
        }
    }

    fn after_ignored(&mut self, line: &str, cursor: usize) -> Option<usize> {
        let bytes = &line.as_bytes()[cursor..];
        if self.comment {
            let Some(end) = line[cursor..].find("-->") else {
                return Some(line.len());
            };
            self.comment = false;
            return Some(cursor + end + 3);
        }
        if bytes[0] == b'`' {
            let count = bytes.iter().take_while(|ch| **ch == b'`').count();
            if self.code == 0 {
                self.code = count;
            } else if self.code == count {
                self.code = 0;
            }
            return Some(cursor + count);
        }
        if self.code != 0 {
            return Some(cursor + 1);
        }
        match bytes[0] {
            b'\\' if bytes.get(1).is_some_and(u8::is_ascii_punctuation) => Some(cursor + 2),
            b'<' if bytes.starts_with(b"<!--") => {
                self.comment = true;
                Some(cursor + 4)
            },
            b'<' if bytes
                .get(1)
                .is_some_and(|ch| ch.is_ascii_alphabetic() || matches!(ch, b'/' | b'!' | b'?')) =>
            {
                Some(html_end(&bytes[1..]).map_or(line.len(), |end| cursor + end + 2))
            },
            _ => None,
        }
    }
}

fn html_block_end(content: &str) -> &'static str {
    [
        ("<pre", "</pre>"),
        ("<script", "</script>"),
        ("<style", "</style>"),
        ("<textarea", "</textarea>"),
        ("<?", "?>"),
        ("<![cdata[", "]]>"),
    ]
    .into_iter()
    .find_map(|(start, end)| content.starts_with(start).then_some(end))
    .unwrap_or("")
}

fn container_content(mut content: &str) -> &str {
    while let Some(rest) = content.strip_prefix('>').or_else(|| {
        ["- ", "* ", "+ "]
            .into_iter()
            .find_map(|prefix| content.strip_prefix(prefix))
    }) {
        content = rest.trim_start();
    }
    content
}

fn html_end(input: &[u8]) -> Option<usize> {
    let mut quote = None;
    for (index, &ch) in input.iter().enumerate() {
        match quote {
            Some(delimiter) if delimiter == ch => quote = None,
            None if matches!(ch, b'\'' | b'"') => quote = Some(ch),
            None if ch == b'>' => return Some(index),
            _ => {},
        }
    }
    None
}

fn link(line: &str, start: usize) -> Option<(Range<usize>, usize)> {
    let input = line[start..].trim_start();
    let start = line.len() - input.len();
    let (destination, rest) = if let Some(angle) = input.strip_prefix('<') {
        let (path, rest) = angle.split_once('>')?;
        ((start + 1)..(start + 1 + path.len()), rest)
    } else {
        let end = input.find(|ch: char| ch.is_whitespace() || matches!(ch, '(' | ')'))?;
        (start..(start + end), &input[end..])
    };
    let close = rest.trim_start();
    let end = if close.starts_with(')') {
        line.len() - close.len() + 1
    } else {
        if close.len() == rest.len() {
            return None;
        }
        let quote = close.chars().next().filter(|ch| matches!(ch, '"' | '\''))?;
        let (_, tail) = close[1..].split_once(quote)?;
        let tail = tail.trim_start().strip_prefix(')')?;
        line.len() - tail.len()
    };
    (!destination.is_empty()).then_some((destination, end))
}
