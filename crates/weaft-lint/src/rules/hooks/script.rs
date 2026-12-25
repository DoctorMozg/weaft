//! Text checks on POSIX hook scripts.

use crate::finding::Finding;
use crate::hosts::rules::{WLH003, WLH004};
use crate::rules::hooks::runner::Runner;
use crate::rules::hooks::shell::emits_context;
use crate::rules::hooks::shell::{RunMode, Shell, Syntax, computed_path, simple_words};
use std::collections::BTreeSet;

impl Runner<'_> {
    pub(crate) fn sourced(
        &self,
        text: &str,
        visited: &mut BTreeSet<String>,
        findings: &mut Vec<Finding>,
    ) {
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some(words) = simple_words(line) else {
                break;
            };
            let [program, args @ ..] = words.as_slice() else {
                continue;
            };
            match (program.text.as_str(), args) {
                ("source" | ".", [target])
                    if !target.literal_dollar
                        && (target.text.starts_with('$') || target.text.contains('/')) =>
                {
                    if let Some(script) = self.resolve(&target.text, Syntax::Posix) {
                        self.read_script(
                            &script,
                            RunMode::Interpreted(Shell::Posix),
                            visited,
                            findings,
                        );
                    }
                    // Sourced code can change directory or shell state.
                    break;
                },
                ("set" | "export" | "true", _) => {},
                _ => break,
            }
        }
    }

    pub(crate) fn posix_text(&self, text: &str, path: Option<&str>, findings: &mut Vec<Finding>) {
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
                    self.warn(
                        &WLH003,
                        format!("{location} expands an unquoted hook root"),
                        findings,
                    );
                }
                if self.file.ctx.profiles.contains("authoring") && computed_path(&words) {
                    self.warn(
                        &WLH003,
                        format!("{location} computes a hook script path at runtime"),
                        findings,
                    );
                }
            }
            pipefail = pipefail_option(line).unwrap_or(pipefail);
            if pipefail && truncates_pipeline(line) {
                self.warn(&WLH004, format!("{location} truncates a pipeline under `pipefail` without handling its exit status"), findings);
            }
            if let Some(argument) = line.strip_prefix("eval ") {
                if (reads_input && argument.contains('$'))
                    || argument.contains("$(cat)")
                    || argument.contains("$(</dev/stdin)")
                {
                    self.warn(
                        &WLH004,
                        format!("{location} evaluates hook input as shell code"),
                        findings,
                    );
                }
            }
            reads_input |= line.starts_with("read ")
                || line.contains("=$(cat)")
                || line.contains("=$(</dev/stdin)");
            if unescaped_json(line) {
                self.warn(
                    &WLH004,
                    format!("{location} interpolates a shell variable into JSON without escaping"),
                    findings,
                );
            }
            if emits_context(self.event, line) {
                self.warn(&WLH004, format!("{location} emits `additionalContext`, which this compaction event does not inject"), findings);
            }
        }
    }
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
