use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Context {
    Link,
    Prose,
    Code,
    Runtime,
}

pub(super) struct Candidate {
    pub literal: String,
    pub context: Context,
}

pub(super) fn candidates(source: &Path, text: &str) -> Vec<Candidate> {
    let extension = source.extension().and_then(|name| name.to_str());
    let mut output = Vec::new();
    if extension == Some("json") {
        if let Ok(value) = serde_json::from_str(text) {
            json_candidates(&value, &mut output);
            return output;
        }
    }
    if matches!(extension, Some("md" | "markdown" | "mdx")) {
        markdown(text, &mut output);
    } else {
        words(text, Context::Runtime, &mut output);
    }
    output
}

fn json_candidates(value: &serde_json::Value, output: &mut Vec<Candidate>) {
    match value {
        serde_json::Value::String(text) => words(text, Context::Runtime, output),
        serde_json::Value::Array(entries) => {
            for value in entries {
                json_candidates(value, output);
            }
        },
        serde_json::Value::Object(entries) => {
            for value in entries.values() {
                json_candidates(value, output);
            }
        },
        _ => {},
    }
}

fn markdown(text: &str, output: &mut Vec<Candidate>) {
    let mut fence = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            } else {
                words(line, Context::Runtime, output);
            }
        } else if let Some(marker) = ["```", "~~~"]
            .into_iter()
            .find(|marker| trimmed.starts_with(marker))
        {
            fence = Some(marker);
        } else {
            prose(line, output);
        }
    }
}

fn prose(mut line: &str, output: &mut Vec<Candidate>) {
    if line.trim_start().starts_with('[') {
        if let Some((_, tail)) = line.split_once("]:") {
            let tail = tail.trim_start();
            let target = tail
                .strip_prefix('<')
                .and_then(|angle| angle.split_once('>'))
                .map(|(target, _)| target)
                .or_else(|| tail.split_whitespace().next());
            if let Some(target) = target {
                push(output, target, Context::Link);
                return;
            }
        }
    }
    while let Some((label, tail)) = line.split_once("](") {
        if !label.contains('[') {
            break;
        }
        let Some((target, rest)) = link(tail.trim_start()) else {
            break;
        };
        words(label, Context::Prose, output);
        push(output, target, Context::Link);
        line = rest;
    }
    words(line, Context::Prose, output);
}

fn link(text: &str) -> Option<(&str, &str)> {
    if let Some(angle) = text.strip_prefix('<') {
        let (target, tail) = angle.split_once('>')?;
        return Some((target, tail.split_once(')')?.1));
    }
    let mut depth = 0;
    for (index, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return Some((&text[..index], &text[index + 1..])),
            ')' => depth -= 1,
            ch if ch.is_whitespace() && depth == 0 => {
                let tail = text[index..].trim_start();
                let title = tail.strip_prefix(['"', '\''])?;
                return Some((&text[..index], title.split_once(')')?.1));
            },
            _ => {},
        }
    }
    None
}

fn words(text: &str, context: Context, output: &mut Vec<Candidate>) {
    let mut word = String::new();
    let mut quote = None;
    let mut substitution = 0;
    for ch in text.chars() {
        if (ch == '(' && word.ends_with('$')) || substitution > 0 {
            substitution += usize::from(ch == '(');
            substitution -= usize::from(ch == ')');
            word.push(ch);
        } else if let Some(delimiter) = quote {
            if ch == delimiter {
                quote = None;
                if delimiter == '`' && context == Context::Prose {
                    words(&word, Context::Code, output);
                    word.clear();
                }
            } else {
                word.push(ch);
            }
        } else if word.is_empty() && matches!(ch, '\'' | '"' | '`') {
            quote = Some(ch);
        } else if ch.is_whitespace() || matches!(ch, ';' | '|' | '&' | '=' | '(' | ')' | '<' | '>')
        {
            push(output, &word, context);
            word.clear();
        } else {
            word.push(ch);
        }
    }
    push(output, &word, context);
}

fn push(output: &mut Vec<Candidate>, text: &str, context: Context) {
    let path = if context == Context::Prose {
        text.trim_start_matches(['[', '*'])
            .trim_end_matches([',', '.', ':', '!'])
    } else {
        text
    };
    if path.is_empty() || path.starts_with(['#', '/', '\\']) || path.contains("://") {
        return;
    }
    if context == Context::Link
        && path
            .split('/')
            .next()
            .is_some_and(|part| part.contains(':'))
    {
        return;
    }
    if context == Context::Link
        || ["./", "../", "references/"]
            .into_iter()
            .any(|prefix| path.starts_with(prefix))
        || (context == Context::Code && path.contains('/'))
        || (context == Context::Runtime
            && path.contains('/')
            && path
                .rsplit('/')
                .next()
                .is_some_and(|name| name.contains('.')))
        || (path.starts_with(['$', '~']) && (path.contains('/') || path.starts_with("$(")))
    {
        output.push(Candidate {
            literal: path.to_owned(),
            context,
        });
    }
}
