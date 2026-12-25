//! Match installed paths against the layout tables.

use std::str::RSplit;

use super::evidence::PluginScope;
use super::packages::{
    ANTIGRAVITY_NESTED_AGENT, ANTIGRAVITY_PACKAGE, CLAUDE_COMMAND, CURSOR_COMMAND, CURSOR_RULE,
    HOST_TARGET_LAYOUTS, PACKAGE_AGENTS, PACKAGE_HOOKS, PACKAGE_SKILLS, SHARED_COMMANDS,
    shared_entry,
};
use super::table::{Entry, TABLE};
use crate::file_kind::FileKind;
use crate::paths::has_extension;

/// Find the first entry whose pattern matches the slash-separated path suffix.
pub fn classify(rel: &str) -> Option<&'static Entry> {
    classify_suffix(TABLE, rel)
}

fn classify_suffix(entries: &'static [Entry], rel: &str) -> Option<&'static Entry> {
    let path: Vec<_> = rel
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    entries
        .iter()
        .find(|entry| matches_suffix(entry.pattern.rsplit('/'), &path))
}

/// Classify installed paths before consulting package evidence.
pub(crate) fn classify_installed(rel: &str) -> Option<Discovered> {
    classify(rel)
        .map(|entry| Discovered {
            entry,
            automatic: false,
        })
        .or_else(|| {
            native_target_layout(rel).map(|entry| Discovered {
                entry,
                automatic: true,
            })
        })
}

pub(super) fn native_target_layout(rel: &str) -> Option<&'static Entry> {
    classify_suffix(HOST_TARGET_LAYOUTS, rel)
        .filter(|entry| entry.kind != FileKind::PiAgent || !rel.ends_with(".chain.md"))
}

/// Match from the end so only complete path components can satisfy a pattern.
pub(super) fn matches_suffix(mut pattern: RSplit<'_, char>, mut path: &[&str]) -> bool {
    while let Some(part) = pattern.next() {
        if part == "**" {
            return (0..=path.len())
                .rev()
                .any(|remaining| matches_suffix(pattern.clone(), &path[..remaining]));
        }

        let Some((name, prefix)) = path.split_last() else {
            return false;
        };
        let matches = match part.strip_prefix('*') {
            Some(suffix) => name.ends_with(suffix),
            None => *name == part,
        };
        if !matches {
            return false;
        }
        path = prefix;
    }
    true
}

/// A discovered entry. `automatic` marks layouts older releases never checked: their errors become
/// warnings and unreadable files are skipped, so an upgrade does not fail a passing run.
pub(crate) struct Discovered {
    pub entry: &'static Entry,
    pub automatic: bool,
}

pub(super) fn plugin_component(component: &str, scope: &PluginScope) -> Option<&'static Entry> {
    let claude = scope.hosts.contains("claude-code");
    let cursor = scope.hosts.contains("cursor");
    let codex = scope.hosts.contains("codex");
    let antigravity = scope.hosts.contains(ANTIGRAVITY_PACKAGE.host);
    if has_extension(component, &["json"]) {
        return shared_entry(
            &PACKAGE_HOOKS,
            &[
                scope.reads_hook("claude-code", component),
                scope.reads_hook("cursor", component),
                scope.reads_hook("codex", component),
                scope.reads_hook(ANTIGRAVITY_PACKAGE.host, component),
            ],
        );
    }

    let parts: Vec<_> = component.split('/').collect();
    if matches!(parts.as_slice(), ["skills", _, "SKILL.md"]) {
        return shared_entry(&PACKAGE_SKILLS, &[claude, cursor, codex, antigravity]);
    }
    match parts.as_slice() {
        ["agents", name] => {
            let markdown = has_extension(name, &["md"]);
            shared_entry(
                &PACKAGE_AGENTS,
                &[
                    claude && markdown,
                    cursor && cursor_markdown(name),
                    antigravity && markdown,
                ],
            )
        },
        ["agents", _, "agent.md"] if antigravity => Some(&ANTIGRAVITY_NESTED_AGENT),
        ["commands", name] if claude && has_extension(name, &["md"]) => {
            if cursor {
                Some(&SHARED_COMMANDS)
            } else {
                Some(&CLAUDE_COMMAND)
            }
        },
        ["commands", name]
            if cursor && (cursor_markdown(name) || has_extension(name, &["txt"])) =>
        {
            Some(&CURSOR_COMMAND)
        },
        ["rules", tail @ ..] if cursor && tail.last().is_some_and(|name| cursor_markdown(name)) => {
            Some(&CURSOR_RULE)
        },
        _ => None,
    }
}

fn cursor_markdown(name: &str) -> bool {
    has_extension(name, &["md", "mdc", "markdown"])
}
