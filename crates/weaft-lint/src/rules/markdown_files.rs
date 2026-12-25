//! Runs the content, tool, reference and guideline rules over each Markdown prompt file.

use crate::config::AUTHORING;
use crate::context::Context;
use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::frontmatter;
use crate::hosts::rules::{WLA007, WLG003, WLS004, WLS010, WLS014};
use crate::hosts::{ANTIGRAVITY, ArtifactKind, CLAUDE, CURSOR, OPENCODE, PI};
use crate::markdown::blocks::Markdown;
use crate::rules::content::fields::{FieldCheck, reported};
use crate::rules::content::{
    Content, check_new_host_requirements, duplicate_findings, is_agent, is_skill,
};
use crate::rules::references::PathCheck;
use crate::rules::tools::instructions::settings_bash_grants;
use std::collections::BTreeSet;
use std::path::Path;
use yaml_serde::Value;

pub(crate) fn check(ctx: &Context, findings: &mut Vec<Finding>) {
    let first = findings.len();
    check_files(ctx, findings);
    drop_generic_beside_specific(findings, first);
}

/// A specific guidance finding replaces the generic ones raised earlier for the same path.
fn drop_generic_beside_specific(findings: &mut Vec<Finding>, first: usize) {
    let specific: BTreeSet<_> = findings[first..]
        .iter()
        .filter(|finding| finding.rule() == &WLS010)
        .map(|finding| finding.path.clone())
        .collect();
    if !specific.is_empty() {
        findings.retain(|finding| {
            ![&WLS004, &WLA007].contains(&finding.rule()) || !specific.contains(&finding.path)
        });
    }
}

fn check_files(ctx: &Context, findings: &mut Vec<Finding>) {
    for file in &ctx.files {
        if file.kind.is_json() {
            if file.kind == FileKind::HostSettings && ctx.host_reads(CLAUDE, file) {
                settings_bash_grants(file, findings);
            }
            continue;
        }
        let markdown = Markdown::read(file);
        let view = Content {
            ctx,
            file,
            markdown,
        };
        view.check(findings);
    }
    if let Some(compiled) = ctx.evidence.compiled() {
        for (path, asset) in &compiled.assets {
            let Some(contents) = &asset.contents else {
                continue;
            };
            if !compiled.paths.contains(path)
                || Path::new(path).extension().is_none_or(|ext| ext != "md")
                || ctx.discovery.classify(path).is_some()
            {
                continue;
            }
            for &host in &ctx.hosts {
                let Some(root) = ctx.discovery.plugin_root(host, path) else {
                    continue;
                };
                let Ok(relative) = Path::new(path).strip_prefix(root) else {
                    continue;
                };
                if relative.starts_with("shared") || relative.starts_with("references") {
                    PathCheck {
                        ctx,
                        path,
                        skill: false,
                    }
                    .check(
                        Some(host),
                        &Markdown::read_body(contents, 1).prose,
                        findings,
                    );
                }
            }
        }
    }
}

impl Content<'_> {
    fn check(&self, out: &mut Vec<Finding>) {
        let file = self.file;
        let host = file.entry.and_then(|entry| {
            entry
                .primary
                .into_iter()
                .chain(entry.readers.iter().map(|reader| reader.host))
                .find(|host| self.ctx.host_reads(host, file))
        });
        for line in &self.markdown.unclosed {
            out.push(reported(&WLS014, &file.rel, host, Some(*line),
                "Code fence remains open through the end of its Markdown container")
                .with_help("Close it with a fence using the same delimiter and at least the opening length so later content is prose."));
        }
        PathCheck {
            ctx: self.ctx,
            path: &file.rel,
            skill: is_skill(file.kind),
        }
        .check(host, &self.markdown.prose, out);
        let authoring = self.ctx.profiles.contains(AUTHORING);
        if authoring {
            self.check_prose_guidelines(host, out);
        }
        self.check_host_fields(authoring, out);
        let Some(frontmatter) = &file.frontmatter else {
            return;
        };
        let Some(mapping) = &frontmatter.mapping else {
            if file.reported_kind != FileKind::Prompt
                && self
                    .ctx
                    .discovery
                    .classify(&file.rel)
                    .is_some_and(|entry| entry.automatic)
            {
                out.extend(duplicate_findings(&file.rel, host, frontmatter));
            }
            return;
        };
        if authoring && (is_skill(file.kind) || is_agent(file.kind)) {
            FieldCheck {
                path: &file.rel,
                host,
                frontmatter,
                mapping,
            }
            .description_guidelines(is_skill(file.kind), out);
        }
    }

    fn check_host_fields(&self, authoring: bool, out: &mut Vec<Finding>) {
        let file = self.file;
        let frontmatter = file.frontmatter.as_ref();
        let alternates = self
            .ctx
            .discovery
            .additional_target_layouts(&file.rel, file.kind);
        for host in [CLAUDE, CURSOR, OPENCODE, ANTIGRAVITY, PI] {
            let kind = alternates
                .clone()
                .find_map(|(reader, kind)| {
                    (reader == host && self.ctx.hosts.contains(host)).then_some(kind)
                })
                .or_else(|| {
                    self.ctx
                        .host_reads(host, file)
                        .then(|| host_file_kind(host, file.kind))
                });
            let Some(kind) = kind else {
                continue;
            };
            if matches!(host, ANTIGRAVITY | PI) && frontmatter.is_none_or(|fm| fm.error.is_none()) {
                check_new_host_requirements(file, host, kind, out);
            }
            if let Some((frontmatter, mapping)) =
                frontmatter.and_then(|fm| Some((fm, fm.mapping.as_ref()?)))
            {
                let check = FieldCheck {
                    path: &file.rel,
                    host: Some(host),
                    frontmatter,
                    mapping,
                };
                self.check_fields(&check, kind, out);
                if host == CLAUDE {
                    self.check_claude_fields(&check, kind, authoring, out);
                }
            }
        }
    }

    fn check_claude_fields(
        &self,
        check: &FieldCheck<'_>,
        kind: FileKind,
        authoring: bool,
        out: &mut Vec<Finding>,
    ) {
        if kind == FileKind::ClaudeSubagent {
            if authoring {
                let fields: &[&str] = if self.ctx.evidence.is_compiled() {
                    &["tools", "model"]
                } else {
                    &["tools", "model", "effort", "maxTurns"]
                };
                check.agent_contract(fields, out);
            }
            self.claude_tools(check, true, authoring, out);
        }
        if is_skill(kind) || kind == FileKind::ClaudeCommand {
            self.claude_tools(check, false, authoring, out);
            if authoring && is_skill(kind) {
                check.description_xml(out);
            }
        }
    }
}

pub(crate) fn authored(
    path: &str,
    contents: &str,
    kind: ArtifactKind,
    authoring: bool,
) -> Vec<Finding> {
    let Some(frontmatter) = frontmatter::parse(contents) else {
        return Vec::new();
    };
    let Some(mapping) = &frontmatter.mapping else {
        return duplicate_findings(path, None, &frontmatter);
    };
    let mut out = Vec::new();
    if authoring && matches!(kind, ArtifactKind::Skill | ArtifactKind::Subagent) {
        let check = FieldCheck {
            path,
            host: None,
            frontmatter: &frontmatter,
            mapping,
        };
        if kind == ArtifactKind::Subagent {
            check.agent_name(&mut out);
        }
        if let Some(description) = mapping.get("description").and_then(Value::as_str) {
            if !description.contains('\n') && check.block_description() {
                out.push(check.field(
                    &WLG003,
                    "description",
                    "Use a one-line description for the listing",
                ));
            }
        }
    }
    out
}

fn host_file_kind(host: &str, kind: FileKind) -> FileKind {
    match (host, kind) {
        (ANTIGRAVITY, FileKind::ClaudeSkill) => FileKind::AgentSkill,
        (PI, FileKind::AntigravityAgent) => FileKind::PiAgent,
        _ => kind,
    }
}
