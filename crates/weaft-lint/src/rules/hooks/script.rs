//! Text checks on POSIX hook scripts, independent of how the script was found.

use crate::hosts::rules::{Rule, WLH003, WLH004};
use crate::rules::hooks::shell::{computed_path, emits_context, simple_words};

/// Warnings for one POSIX script or command line, as the rule and message to report.
pub(super) fn posix_warnings(
    text: &str,
    path: Option<&str>,
    event: &str,
    authoring: bool,
) -> Vec<(&'static Rule, String)> {
    let mut warnings = Vec::new();
    let mut pipefail = false;
    let mut reads_input = false;
    for (index, line) in text.lines().map(str::trim).enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let location = path.map_or_else(
            || "shell command".to_owned(),
            |path| format!("`{path}` line {}", index + 1),
        );
        if let Some(words) = simple_words(line) {
            if words.iter().any(|word| word.unquoted_root) {
                warnings.push((&WLH003, format!("{location} expands an unquoted hook root")));
            }
            if authoring && computed_path(&words) {
                warnings.push((
                    &WLH003,
                    format!("{location} computes a hook script path at runtime"),
                ));
            }
        }
        pipefail = pipefail_option(line).unwrap_or(pipefail);
        if pipefail && truncates_pipeline(line) {
            warnings.push((&WLH004, format!("{location} truncates a pipeline under `pipefail` without handling its exit status")));
        }
        if let Some(argument) = line.strip_prefix("eval ") {
            if (reads_input && argument.contains('$'))
                || argument.contains("$(cat)")
                || argument.contains("$(</dev/stdin)")
            {
                warnings.push((
                    &WLH004,
                    format!("{location} evaluates hook input as shell code"),
                ));
            }
        }
        reads_input |= line.starts_with("read ")
            || line.contains("=$(cat)")
            || line.contains("=$(</dev/stdin)");
        if unescaped_json(line) {
            warnings.push((
                &WLH004,
                format!("{location} interpolates a shell variable into JSON without escaping"),
            ));
        }
        if emits_context(event, line) {
            warnings.push((&WLH004, format!("{location} emits `additionalContext`, which this compaction event does not inject")));
        }
    }
    warnings
}

fn pipefail_option(line: &str) -> Option<bool> {
    let mut words = line.split_ascii_whitespace();
    if words.next()? != "set" {
        return None;
    }
    let flag = words.next()?;
    let enabled = flag.starts_with('-');
    ((enabled || flag.starts_with('+')) && flag.ends_with('o') && words.next() == Some("pipefail"))
        .then_some(enabled)
}

fn truncates_pipeline(line: &str) -> bool {
    if line.contains("||")
        || line.contains("&&")
        || line.starts_with(['!', '(', '{'])
        || line.starts_with("if ")
        || line.starts_with("while ")
        || line.starts_with("until ")
    {
        return false;
    }
    let Some((producer, consumer)) = line.rsplit_once('|') else {
        return false;
    };
    let Some(producer) = simple_words(producer) else {
        return false;
    };
    let Some(consumer) = simple_words(consumer) else {
        return false;
    };
    producer.first().is_some_and(|word| {
        matches!(
            word.text.as_str(),
            "yes" | "cat" | "find" | "grep" | "rg" | "sort" | "seq" | "git"
        )
    }) && consumer
        .first()
        .is_some_and(|word| word.text == "head" || word.text == "/usr/bin/head")
}

fn unescaped_json(line: &str) -> bool {
    let Some(body) = line
        .strip_prefix("echo ")
        .or_else(|| line.strip_prefix("printf "))
    else {
        return false;
    };
    let Some(json) = body
        .strip_prefix("\"{\\\"")
        .and_then(|body| body.strip_suffix('"'))
    else {
        return false;
    };
    json.split_once("\\\"$").is_some_and(|(_, value)| {
        value
            .trim_start_matches('{')
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
    })
}
