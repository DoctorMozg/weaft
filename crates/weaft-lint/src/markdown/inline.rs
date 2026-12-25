//! Inline Markdown scanning: code spans and quoted text.

pub(crate) fn code_spans(line: &str) -> Vec<(usize, usize, &str)> {
    let mut spans = Vec::new();
    let mut offset = 0;
    while let Some(ticks) = line[offset..].find('`') {
        let start = offset + ticks;
        let length = line[start..]
            .bytes()
            .take_while(|byte| *byte == b'`')
            .count();
        offset = start + length;
        if line[..start].ends_with('\\') {
            continue;
        }
        let mut search = offset;
        while let Some(next) = line[search..].find('`') {
            let end = search + next;
            let closing = line[end..].bytes().take_while(|byte| *byte == b'`').count();
            search = end + closing;
            if closing == length {
                spans.push((start, search, line[offset..end].trim()));
                offset = search;
                break;
            }
        }
    }
    spans
}

pub(crate) fn inline_text(line: &str, include_code: bool) -> String {
    let mut text = String::new();
    let mut cursor = 0;
    for (start, end, code) in code_spans(line) {
        text.push_str(&line[cursor..start]);
        if include_code {
            text.push_str(code);
        } else {
            text.push(' ');
        }
        cursor = end;
    }
    text.push_str(&line[cursor..]);
    strip_quoted_text(&text)
}

fn strip_quoted_text(text: &str) -> String {
    let mut result = String::new();
    let mut offset = 0;
    for range in quote_spans(text) {
        result.push_str(&text[offset..range.start]);
        result.push(' ');
        offset = range.end;
    }
    result.push_str(&text[offset..]);
    result
}

pub(crate) fn quote_spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut offset = 0;
    while let Some((start, mark)) = text[offset..]
        .char_indices()
        .find(|(_, mark)| matches!(mark, '"' | '\'' | '“' | '‘'))
    {
        let start = offset + start;
        let content = start + mark.len_utf8();
        offset = content;
        if text[..start].ends_with('\\')
            || (mark == '\'' && text[..start].ends_with(char::is_alphanumeric))
        {
            continue;
        }
        let close = match mark {
            '“' => '”',
            '‘' => '’',
            other => other,
        };
        if let Some(end) = text[content..].find(close) {
            offset = content + end + close.len_utf8();
            ranges.push(start..offset);
        }
    }
    ranges
}
