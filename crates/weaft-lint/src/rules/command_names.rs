//! Advisory for Claude command and skill files that share a slash name.

use std::collections::BTreeMap;

use crate::context::Context;
use crate::file_kind::FileKind;
use crate::finding::{Finding, Severity};
use crate::hosts::{CLAUDE, rules::WLX008};
use crate::paths::strip_layout_root;
use crate::spec::{Basis, Example, RuleSpec};

const COMMAND: (&str, &str) = (".claude/commands/review.md", "Review a sample.\n");
const SKILL: (&str, &str) = (
    ".claude/skills/review/SKILL.md",
    "---\nname: review\ndescription: Review a sample.\n---\nReview a sample.\n",
);
const CONFIG: &str = "version = 1\nhosts = [\"claude-code\"]\n";

pub const SPECS: &[RuleSpec] = &[RuleSpec {
    rule: &WLX008,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "A Claude Code command and skill share a slash name in the same project or plugin scope.",
    hosts: &[CLAUDE],
    source: "https://code.claude.com/docs/en/skills#resolve-skills-that-share-a-name",
    checked_on: "2026-12-27",
    counterparts: &[],
    pass: Example {
        files: &[COMMAND],
        config: CONFIG,
    },
    fail: Example {
        files: &[COMMAND, SKILL],
        config: CONFIG,
    },
}];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Scope<'a> {
    Project(&'a str),
    Plugin(&'a str),
}

pub fn check(ctx: &Context, out: &mut Vec<Finding>) {
    let files = || ctx.files.iter().filter(|file| ctx.host_reads(CLAUDE, file));
    let mut skills = BTreeMap::new();
    for file in files().filter(|file| file.kind == FileKind::ClaudeSkill) {
        let Some((root, rest)) = layout_parts(ctx, &file.rel, "skills/") else {
            continue;
        };
        let Some(directory) = rest.strip_suffix("/SKILL.md") else {
            continue;
        };
        let name = file
            .frontmatter
            .as_ref()
            .and_then(|frontmatter| frontmatter.mapping.as_ref())
            .and_then(|mapping| mapping.get("name"))
            .and_then(yaml_serde::Value::as_str);
        skills
            .entry((root, name.unwrap_or(directory)))
            .or_insert(&file.rel);
        if matches!(root, Scope::Project(_)) {
            skills.entry((root, directory)).or_insert(&file.rel);
        }
    }

    for file in files().filter(|file| file.kind == FileKind::ClaudeCommand) {
        let Some((root, rest)) = layout_parts(ctx, &file.rel, "commands/") else {
            continue;
        };
        let Some(stem) = rest.strip_suffix(".md") else {
            continue;
        };
        let name = stem.replace('/', ":");
        if let Some(skill) = skills.get(&(root, name.as_str())) {
            out.push(
                Finding::new(
                    &WLX008,
                    Severity::Warning,
                    &file.rel,
                    format!(
                        "Claude Code command shares the slash name `{name}` with skill `{skill}`"
                    ),
                )
                .for_host(CLAUDE)
                .with_help("Check which file Claude Code resolves if you intend to use both."),
            );
        }
    }
}

fn layout_parts<'a>(
    ctx: &'a Context,
    path: &'a str,
    directory: &str,
) -> Option<(Scope<'a>, &'a str)> {
    if let Some(plugin) = ctx.discovery.plugin_root(CLAUDE, path).and_then(|root| {
        let relative = strip_layout_root(path, root)?.strip_prefix(directory)?;
        Some((Scope::Plugin(root), relative))
    }) {
        return Some(plugin);
    }
    if let Some(relative) = path.strip_prefix(directory) {
        return Some((Scope::Project(""), relative));
    }
    let (root, relative) = path.rsplit_once(&format!(".claude/{directory}"))?;
    Some((Scope::Project(root), relative))
}
