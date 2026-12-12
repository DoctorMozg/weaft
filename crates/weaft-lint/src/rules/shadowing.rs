//! Find installed files that a selected host supersedes through layout precedence.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use crate::context::{CheckedFile, Context};
use crate::discovery::{
    CURSOR_SUBAGENT_PRECEDENCE, OPENCODE_INSTRUCTION_PRECEDENCE, PRECEDENCE, PrecedenceScope,
};
use crate::finding::{Finding, Severity};
use crate::hosts::rules::{WLX003, WLX004};
use crate::spec::{Basis, Example, RuleSpec};
use crate::walk::markerless_host_root;

const REVIEWER: &str = "---\nname: reviewer\ndescription: Reviews code\n---\nReview the change.\n";
const CURSOR_AGENT: &str = ".cursor/agents/reviewer.md";
const CLAUDE_AGENT: &str = ".claude/agents/review.md";
const CURSOR_CONFIG: &str = "version = 1\nhosts = [\"cursor\"]\n";
const OPENCODE_CONFIG: &str = "version = 1\nhosts = [\"opencode\"]\n";

const SUBAGENT: RuleSpec = RuleSpec {
    rule: &WLX003,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "Subagents in .cursor/agents/ and .claude/agents/ have the same name (or file stem when no name is set) in one project. Cursor gives .cursor/agents/ precedence when both files are loaded in the same workspace.",
    hosts: &[CURSOR_SUBAGENT_PRECEDENCE.host],
    source: CURSOR_SUBAGENT_PRECEDENCE.source,
    checked_on: CURSOR_SUBAGENT_PRECEDENCE.checked_on,
    counterparts: &[],
    pass: Example {
        files: &[(CURSOR_AGENT, REVIEWER)],
        config: CURSOR_CONFIG,
    },
    fail: Example {
        files: &[(CURSOR_AGENT, REVIEWER), (CLAUDE_AGENT, REVIEWER)],
        config: CURSOR_CONFIG,
    },
};

const INSTRUCTION: RuleSpec = RuleSpec {
    rule: &WLX004,
    basis: Basis::Hard,
    default: Severity::Warning,
    trigger: "OpenCode reads AGENTS.md ahead of a discovered CLAUDE.md in the same directory.",
    hosts: &[OPENCODE_INSTRUCTION_PRECEDENCE.host],
    source: OPENCODE_INSTRUCTION_PRECEDENCE.source,
    checked_on: OPENCODE_INSTRUCTION_PRECEDENCE.checked_on,
    counterparts: &[],
    pass: Example {
        files: &[("CLAUDE.md", "# Project instructions\n")],
        config: OPENCODE_CONFIG,
    },
    fail: Example {
        files: &[
            ("AGENTS.md", "# Project instructions\n"),
            ("CLAUDE.md", "# Fallback instructions\n"),
        ],
        config: OPENCODE_CONFIG,
    },
};

pub const SPECS: &[RuleSpec] = &[SUBAGENT, INSTRUCTION];

/// Files in a group can compete for the same slot in the host's loader.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Group<'a> {
    Subagent { root: &'a Path, name: &'a str },
    Instruction(&'a Path),
}

/// Find the highest-ranked installed layout in each group for each selected host.
pub fn check(ctx: &Context, out: &mut Vec<Finding>) {
    for row in PRECEDENCE.iter().filter(|row| ctx.hosts.contains(row.host)) {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for file in ctx
            .files
            .iter()
            .filter(|file| ctx.host_reads(row.host, file))
        {
            let Some(rank) = row.order.iter().position(|kind| *kind == file.kind) else {
                continue;
            };
            let Some(group) = group(&row.scope, file) else {
                continue;
            };
            groups.entry(group).or_default().push((rank, file));
        }

        for (group, candidates) in groups {
            let Some(&(best_rank, winner)) = candidates
                .iter()
                .min_by_key(|(rank, file)| (*rank, &file.rel))
            else {
                continue;
            };
            for (_, file) in candidates.into_iter().filter(|(rank, _)| *rank > best_rank) {
                out.push(shadowed(&group, row.host, file, winner));
            }
        }
    }
}

/// Scope instructions to one directory and subagent names to one checkout.
fn group<'a>(scope: &PrecedenceScope, file: &'a CheckedFile) -> Option<Group<'a>> {
    let directory = file.abs.parent()?;
    Some(match scope {
        PrecedenceScope::ProjectSubagents => Group::Subagent {
            root: project_root(directory)?,
            name: subagent_name(file)?,
        },
        PrecedenceScope::DirectoryInstructions => Group::Instruction(directory),
    })
}

/// Respect repository boundaries even when a scan explicitly includes sibling checkouts.
fn project_root(directory: &Path) -> Option<&Path> {
    for ancestor in directory.ancestors() {
        match fs::metadata(ancestor.join(".git")) {
            Ok(marker) if marker.is_file() || marker.is_dir() => return Some(ancestor),
            Ok(_) => {},
            Err(error) if error.kind() == ErrorKind::NotFound => {},
            // Without a reliable checkout boundary the files cannot safely be grouped.
            Err(_) => return None,
        }
    }
    markerless_host_root(directory)
}

/// Use the filename only when a declared name is absent and the YAML is readable.
fn subagent_name(file: &CheckedFile) -> Option<&str> {
    let frontmatter = file.frontmatter.as_ref();
    if frontmatter.is_some_and(|block| block.error.is_some()) {
        return None;
    }
    if let Some(value) = frontmatter
        .and_then(|block| block.mapping.as_ref())
        .and_then(|mapping| mapping.get("name"))
    {
        return value.as_str();
    }
    file.abs.file_stem()?.to_str()
}

/// Anchor the finding on the superseded file and identify the file the host loads.
fn shadowed(
    group: &Group<'_>,
    host: &'static str,
    file: &CheckedFile,
    winner: &CheckedFile,
) -> Finding {
    match group {
        Group::Subagent { name, .. } => Finding::new(
            SUBAGENT.rule,
            SUBAGENT.default,
            &file.rel,
            format!(
                "Possible `{host}` subagent name collision: `{name}` also appears in the higher-priority layout at `{}`",
                winner.rel
            ),
        )
        .at(
            file.frontmatter
                .as_ref()
                .and_then(|block| block.key_line("name")),
            None,
        )
        .with_help("Recommendation. Rename one subagent if both are intended for the same workspace."),
        Group::Instruction(_) => Finding::new(
            INSTRUCTION.rule,
            INSTRUCTION.default,
            &file.rel,
            format!(
                "`{host}` loads `{}` ahead of this instruction file",
                winner.rel
            ),
        )
        .with_help("Put instructions needed by this host in the higher-priority file."),
    }
    .for_host(host)
}
