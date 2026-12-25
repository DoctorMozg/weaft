//! Block-level Markdown reading: fences, quotes, lists, comments and prose lines.

use crate::markdown::inline::code_spans;

#[derive(Clone, Copy)]
enum Container {
    Quote,
    List(usize),
}

impl Container {
    fn strip(self, line: &str) -> Option<&str> {
        match self {
            Self::Quote => quote_prefix(line),
            Self::List(_) if line.trim().is_empty() => Some(""),
            Self::List(width) => line
                .as_bytes()
                .get(..width)
                .filter(|prefix| prefix.iter().all(|byte| *byte == b' '))
                .and_then(|_| line.get(width..)),
        }
    }
}

fn leading_spaces(text: &str) -> usize {
    text.bytes().take_while(|byte| *byte == b' ').count()
}

fn quote_prefix(line: &str) -> Option<&str> {
    let indent = leading_spaces(line);
    let quote = (indent <= 3).then(|| &line[indent..])?.strip_prefix('>')?;
    Some(quote.strip_prefix([' ', '\t']).unwrap_or(quote))
}

fn list_prefix(line: &str) -> Option<(Container, &str)> {
    let indent = leading_spaces(line);
    if indent > 3 {
        return None;
    }
    let list = &line[indent..];
    let marker = if list.starts_with(['-', '+', '*']) {
        1
    } else {
        let digits = list.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&digits) || !list[digits..].starts_with(['.', ')']) {
            return None;
        }
        digits + 1
    };
    let rest = &list[marker..];
    let spaces = leading_spaces(rest);
    if spaces == 0 {
        return None;
    }
    let padding = if spaces <= 4 { spaces } else { 1 };
    Some((Container::List(indent + marker + padding), &rest[padding..]))
}

#[derive(Default)]
pub(crate) struct Markdown<'a> {
    pub(crate) prose: Vec<ProseLine<'a>>,
    pub(crate) snippets: Vec<Snippet>,
    pub(crate) unclosed: Vec<usize>,
}

pub(crate) struct ProseLine<'a> {
    pub(crate) number: usize,
    pub(crate) text: std::borrow::Cow<'a, str>,
}

pub(crate) struct Snippet {
    pub(crate) start: usize,
    pub(crate) language: String,
    pub(crate) source: String,
    pub(crate) quoted: bool,
}

struct Fence {
    pub(crate) marker: u8,
    width: usize,
    pub(crate) snippet: Snippet,
}

impl Fence {
    pub(crate) fn open(line: &str, number: usize, quoted: bool) -> Option<Self> {
        let (marker, width, rest) = fence_marker(line)?;
        if marker == b'`' && rest.contains('`') {
            return None;
        }
        Some(Self {
            marker,
            width,
            snippet: Snippet {
                start: number,
                language: rest
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase(),
                source: String::new(),
                quoted,
            },
        })
    }

    pub(crate) fn closes(&self, line: &str) -> bool {
        fence_marker(line).is_some_and(|(marker, width, rest)| {
            marker == self.marker && width >= self.width && rest.trim().is_empty()
        })
    }
}

fn fence_marker(line: &str) -> Option<(u8, usize, &str)> {
    let indent = leading_spaces(line);
    if indent > 3 {
        return None;
    }
    let line = &line[indent..];
    let marker = *line.as_bytes().first()?;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let width = line.bytes().take_while(|byte| *byte == marker).count();
    (width >= 3).then(|| (marker, width, &line[width..]))
}

impl<'a> Markdown<'a> {
    pub(crate) fn read_body(body: &'a str, initial_line: usize) -> Self {
        let mut reader = MarkdownReader::default();
        for (index, line) in body.lines().enumerate() {
            reader.line(line, initial_line + index);
        }
        if let Some(open) = reader.fence {
            reader.markdown.unclosed.push(open.snippet.start);
        }
        mask_multiline_code(&mut reader.markdown.prose);
        reader.markdown
    }
}

#[derive(Default)]
struct MarkdownReader<'a> {
    pub(crate) markdown: Markdown<'a>,
    containers: Vec<Container>,
    pub(crate) fence: Option<Fence>,
    in_comment: bool,
    example_section: Option<usize>,
}

impl<'a> MarkdownReader<'a> {
    pub(crate) fn line(&mut self, line: &'a str, number: usize) {
        let mut rest = line;
        let mut matched = 0;
        for container in &self.containers {
            let Some(inner) = container.strip(rest) else {
                break;
            };
            rest = inner;
            matched += 1;
        }
        if self.fenced_line(rest, matched) {
            return;
        }
        self.containers.truncate(matched);
        while let Some((container, inner)) = quote_prefix(rest)
            .map(|inner| (Container::Quote, inner))
            .or_else(|| list_prefix(rest))
        {
            self.containers.push(container);
            rest = inner;
        }
        let quoted = self
            .containers
            .iter()
            .any(|container| matches!(container, Container::Quote));
        if !self.in_comment {
            self.fence = Fence::open(rest, number, quoted);
            if self.fence.is_some() {
                return;
            }
        }
        if leading_spaces(rest) > 3 || rest.starts_with('\t') {
            return;
        }
        let text = strip_comments(rest, &mut self.in_comment);
        if !quoted && self.is_prose(&text) {
            self.markdown.prose.push(ProseLine { number, text });
        }
    }

    fn fenced_line(&mut self, line: &str, matched: usize) -> bool {
        let Some(mut open) = self.fence.take() else {
            return false;
        };
        if matched < self.containers.len() {
            self.markdown.unclosed.push(open.snippet.start);
            return false;
        }
        if open.closes(line) {
            self.markdown.snippets.push(open.snippet);
        } else {
            open.snippet.source.push_str(line);
            open.snippet.source.push('\n');
            self.fence = Some(open);
        }
        true
    }

    fn is_prose(&mut self, text: &str) -> bool {
        if let Some((level, heading)) = markdown_heading(text) {
            if matches!(
                heading.to_ascii_lowercase().as_str(),
                "example" | "examples" | "usage examples"
            ) {
                self.example_section = Some(level);
                return false;
            }
            if self.example_section.is_some_and(|section| level <= section) {
                self.example_section = None;
            }
        }
        self.example_section.is_none()
    }
}

fn strip_comments<'a>(mut text: &'a str, in_comment: &mut bool) -> std::borrow::Cow<'a, str> {
    if !*in_comment && !text.contains("<!--") {
        return text.into();
    }
    let mut prose = String::new();
    loop {
        if *in_comment {
            let Some((_, next)) = text.split_once("-->") else {
                break;
            };
            text = next;
            *in_comment = false;
        }
        let spans = code_spans(text);
        let Some((start, _)) = text.match_indices("<!--").find(|(index, _)| {
            !spans
                .iter()
                .any(|(start, end, _)| (*start..*end).contains(index))
        }) else {
            prose.push_str(text);
            break;
        };
        let (before, after) = text.split_at(start);
        prose.push_str(before);
        let after = &after[4..];
        *in_comment = true;
        text = after;
    }
    prose.into()
}

pub(crate) fn markdown_heading(line: &str) -> Option<(usize, &str)> {
    let line = line.trim();
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let text = line[level..].strip_prefix(char::is_whitespace)?;
    Some((level, text.trim_end_matches('#').trim()))
}

fn mask_multiline_code(lines: &mut [ProseLine<'_>]) {
    let mut start = 0;
    while start < lines.len() {
        if lines[start].text.trim().is_empty() || markdown_heading(&lines[start].text).is_some() {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < lines.len()
            && lines[end].number == lines[end - 1].number + 1
            && !lines[end].text.trim().is_empty()
            && markdown_heading(&lines[end].text).is_none()
        {
            end += 1;
        }
        if end - start > 1
            && lines[start..end]
                .iter()
                .filter(|line| line.text.contains('`'))
                .count()
                >= 2
        {
            mask_paragraph_spans(&mut lines[start..end]);
        }
        start = end;
    }
}

fn mask_paragraph_spans(lines: &mut [ProseLine<'_>]) {
    let paragraph = lines
        .iter()
        .map(|line| line.text.as_ref())
        .collect::<Vec<_>>()
        .join("\n");
    let mut spans = code_spans(&paragraph)
        .into_iter()
        .filter(|(start, end, _)| paragraph[*start..*end].contains('\n'))
        .peekable();
    let mut offset = 0;
    for line in lines {
        let mut cursor = 0;
        let mut remaining = String::new();
        let limit = offset + line.text.len();
        while let Some((start, end, _)) =
            spans.peek().copied().filter(|(start, _, _)| *start < limit)
        {
            let lower = start.saturating_sub(offset);
            let upper = end.min(limit) - offset;
            remaining.push_str(&line.text[cursor..lower]);
            remaining.push(' ');
            cursor = upper;
            if end > limit {
                break;
            }
            spans.next();
        }
        if cursor != 0 {
            remaining.push_str(&line.text[cursor..]);
            line.text = remaining.into();
        }
        offset = limit + 1;
    }
}
