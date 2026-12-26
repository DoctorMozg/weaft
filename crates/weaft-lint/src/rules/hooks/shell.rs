//! Shell dialects and word-level parsing of hook commands.

#[derive(Clone, Copy)]
pub(super) enum Shell {
    Posix,
    Pwsh,
    Unknown,
}

#[derive(Clone, Copy)]
pub(super) enum Syntax {
    Literal,
    Posix,
    PowerShell,
}

#[derive(Clone, Copy)]
pub(super) enum RunMode<'a> {
    Direct(Option<&'a str>),
    Interpreted(Shell, Option<&'a str>),
    Node,
    Other,
}

pub(super) fn root_tail<'a>(value: &'a str, variable: &str, syntax: Syntax) -> Option<&'a str> {
    let prefix = match syntax {
        Syntax::Literal => &[format!("${{{variable}}}")][..],
        Syntax::Posix => &[format!("${{{variable}}}"), format!("${variable}")][..],
        Syntax::PowerShell => &[format!("$env:{variable}"), format!("${{env:{variable}}}")][..],
    };
    prefix
        .iter()
        .find_map(|prefix| value.strip_prefix(prefix)?.strip_prefix('/'))
}

pub(super) fn posix_shebang(text: &str) -> bool {
    let Some(line) = text.lines().next().and_then(|line| line.strip_prefix("#!")) else {
        return false;
    };
    let mut words = line.split_ascii_whitespace();
    let name = words.next().and_then(|program| program.rsplit('/').next());
    let interpreter = match name {
        Some("env") => words.find(|word| *word != "-S"),
        name => name,
    };
    matches!(interpreter, Some("sh" | "bash" | "dash" | "ksh" | "zsh"))
}

#[derive(Default)]
pub(super) struct Word {
    pub(super) text: String,
    pub(super) unquoted_root: bool,
    pub(super) literal_dollar: bool,
}

fn starts_posix_expansion(value: &str, variable: &str) -> bool {
    if let Some(braced) = value.strip_prefix('{') {
        return braced
            .strip_prefix(variable)
            .is_some_and(|tail| tail.starts_with('}'));
    }
    value
        .strip_prefix(variable)
        .is_some_and(|tail| !tail.starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_'))
}

pub(super) fn simple_words(line: &str) -> Option<Vec<Word>> {
    let mut words = Vec::new();
    let mut current = Word::default();
    let mut quote = None;
    let mut started = false;
    let mut characters = line.char_indices();
    while let Some((index, character)) = characters.next() {
        match (quote, character) {
            (None, '\'' | '"') => {
                quote = Some(character);
                started = true;
            },
            (Some(open), character) if open == character => quote = None,
            (None | Some('"'), '\\') => {
                let (_, escaped) = characters.next()?;
                current.literal_dollar |= escaped == '$';
                current.text.push(escaped);
                started = true;
            },
            (None, '#') if !started => break,
            (None, character) if character.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            },
            (None, '|' | '&' | ';' | '<' | '>' | '(' | ')' | '`') => return None,
            (None, '$') => {
                current.unquoted_root |= [
                    "CLAUDE_PROJECT_DIR",
                    "CLAUDE_PLUGIN_ROOT",
                    "CURSOR_PLUGIN_ROOT",
                    "PLUGIN_ROOT",
                ]
                .iter()
                .any(|variable| starts_posix_expansion(&line[index + 1..], variable));
                current.text.push('$');
                started = true;
            },
            (Some('\''), '$') => {
                current.literal_dollar = true;
                current.text.push('$');
            },
            (_, character) => {
                current.text.push(character);
                started = true;
            },
        }
    }
    if quote.is_some() {
        return None;
    }
    if started {
        words.push(current);
    }
    Some(words)
}

pub(super) fn computed_path(words: &[Word]) -> bool {
    let Some((program, args)) = words.split_first() else {
        return false;
    };
    let candidate = match program.text.as_str() {
        "bash" | "sh" | "python" | "python3" | "node" | "source" | "." => args.first(),
        _ => Some(program),
    };
    candidate.is_some_and(|word| {
        !word.literal_dollar
            && (word.text.contains("$(") || word.text.contains('`'))
            && word
                .text
                .rsplit_once('/')
                .is_some_and(|(_, filename)| filename.contains('.'))
    })
}

pub(super) fn emits_context(event: &str, line: &str) -> bool {
    [
        "echo ",
        "printf ",
        "jq -n ",
        "console.log(",
        "Write-Output ",
    ]
    .iter()
    .any(|prefix| line.starts_with(prefix))
        && ineffective_context(event, line)
}

pub(super) fn ineffective_context(event: &str, text: &str) -> bool {
    matches!(event, "PreCompact" | "PostCompact" | "preCompact")
        && (text.contains("\"additionalContext\"") || text.contains("\\\"additionalContext\\\""))
}
