//! Static schema and script checks for installed hooks.

mod claude;
mod cursor;
mod matcher;
mod runner;
mod schema;
mod script;
mod shell;

use crate::context::{CheckedFile, Context};
use crate::file_kind::FileKind;
use crate::finding::{Finding, Severity};
use crate::hosts::rules::{Rule, WLH001, WLH002, WLH003, WLH004};
use crate::paths::normalize_from;
use crate::rules::plain_files::plain_metadata;
use crate::spec::{Basis, Example, RuleSpec};
use std::path::Path;

pub(crate) const CLAUDE: &str = "claude-code";

pub(crate) const CURSOR: &str = "cursor";

pub(crate) const CODEX: &str = "codex";

pub(crate) const ANTIGRAVITY: &str = "antigravity";

const HOSTS: &[&str] = &[CLAUDE, CURSOR];

const SCRIPT_HOSTS: &[&str] = &[CLAUDE, CURSOR, CODEX, ANTIGRAVITY];

const SOURCE: &str = "https://code.claude.com/docs/en/hooks";

pub(crate) const CHECKED: &str = "2026-12-13";

const SCRIPT_EVIDENCE_CHECKED: &str = "2026-12-13 (Claude Code), 2026-12-18 (Antigravity)";

const SETTINGS: &str = ".claude/settings.json";

const SCRIPT: &str = ".claude/hooks/check.sh";

const SAFE_SCRIPT: &str = "#!/usr/bin/env bash\nset -o pipefail\nyes | head -n 1 || true\n";

const LITERAL: &str = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"bash","args":["${CLAUDE_PROJECT_DIR}/.claude/hooks/check.sh"]}]}]}}"#;

pub const SPECS: &[RuleSpec] = &[
    RuleSpec {
        rule: &WLH001,
        basis: Basis::Hard,
        default: Severity::Warning,
        trigger: "An evidenced Claude or Cursor hook configuration has malformed JSON, a verifiably invalid field or matcher, or an unrecognized event.",
        hosts: HOSTS,
        source: SOURCE,
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(SETTINGS, LITERAL), (SCRIPT, SAFE_SCRIPT)],
            config: "",
        },
        fail: Example {
            files: &[(
                SETTINGS,
                r#"{"hooks":{"PreToolUse":[{"matcher":"[","hooks":[{"type":"command","command":"true"}]}]}}"#,
            )],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLH002,
        basis: Basis::Hard,
        default: Severity::Warning,
        trigger: "A hook invokes a missing static script in a known runtime root, or directly invokes a file with no Unix execute bit.",
        hosts: SCRIPT_HOSTS,
        source: "[Claude Code hook paths](https://code.claude.com/docs/en/hooks#reference-scripts-by-path), [Antigravity plugin lifecycle hooks](https://antigravity.google/docs/build-plugins/#lifecycle-hooks)",
        checked_on: SCRIPT_EVIDENCE_CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(SETTINGS, LITERAL), (SCRIPT, SAFE_SCRIPT)],
            config: "",
        },
        fail: Example {
            files: &[(SETTINGS, LITERAL)],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLH003,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A known shell expands an unquoted hook root, or uses a computed script path or inline interpreter code covered by the authoring profile.",
        hosts: SCRIPT_HOSTS,
        source: "[Claude Code command forms](https://code.claude.com/docs/en/hooks#exec-form-and-shell-form), [Antigravity native hook schema](https://antigravity.google/docs/hooks/#schema-and-file-format)",
        checked_on: SCRIPT_EVIDENCE_CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(SETTINGS, LITERAL), (SCRIPT, SAFE_SCRIPT)],
            config: "",
        },
        fail: Example {
            files: &[
                (
                    SETTINGS,
                    r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"bash ${CLAUDE_PROJECT_DIR}/.claude/hooks/check.sh","shell":"bash"}]}]}}"#,
                ),
                (SCRIPT, SAFE_SCRIPT),
            ],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLH004,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A hook uses a provable unsafe shell idiom or returns compaction context the event does not apply.",
        hosts: HOSTS,
        source: SOURCE,
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(SETTINGS, LITERAL), (SCRIPT, SAFE_SCRIPT)],
            config: "",
        },
        fail: Example {
            files: &[
                (SETTINGS, LITERAL),
                (
                    SCRIPT,
                    "#!/usr/bin/env bash\nset -o pipefail\nyes | head -n 1\n",
                ),
            ],
            config: "",
        },
    },
];

pub(crate) const CLAUDE_EVENTS: &[&str] = &[
    "CwdChanged",
    "DirectoryAdded",
    "ConfigChange",
    "Elicitation",
    "ElicitationResult",
    "FileChanged",
    "InstructionsLoaded",
    "Interrupt",
    "MessageDisplay",
    "Notification",
    "PermissionRequest",
    "PermissionDenied",
    "PostCompact",
    "PostModelSwitch",
    "PostToolBatch",
    "PostToolUse",
    "PostToolUseFailure",
    "PreCompact",
    "PreModelSwitch",
    "PreSkillShellCommand",
    "PreToolUse",
    "SessionEnd",
    "SessionStart",
    "Setup",
    "Stop",
    "StopFailure",
    "SubagentStart",
    "SubagentStop",
    "TaskCompleted",
    "TeammateIdle",
    "UserPromptExpansion",
    "UserPromptSubmit",
    "WorktreeCreate",
    "WorktreeRemove",
];

pub(crate) const CURSOR_EVENTS: &[&str] = &[
    "afterAgentResponse",
    "afterAgentThought",
    "afterFileEdit",
    "afterMCPExecution",
    "afterShellExecution",
    "afterTabFileEdit",
    "beforeMCPExecution",
    "beforeReadFile",
    "beforeShellExecution",
    "beforeSubmitPrompt",
    "beforeTabFileRead",
    "postToolUse",
    "postToolUseFailure",
    "preCompact",
    "preToolUse",
    "sessionEnd",
    "sessionStart",
    "stop",
    "subagentStart",
    "subagentStop",
    "workspaceOpen",
];

pub(crate) struct HookFile<'a> {
    pub(crate) ctx: &'a Context,
    pub(crate) file: &'a CheckedFile,
    pub(crate) host: &'static str,
    pub(crate) plugin: Option<&'a str>,
    pub(crate) project: Option<&'a str>,
}

impl<'a> HookFile<'a> {
    pub(crate) fn new(ctx: &'a Context, file: &'a CheckedFile, host: &'static str) -> Self {
        let plugin = ctx.discovery.plugin_root(host, &file.rel);
        let layouts = if host == CLAUDE {
            &[SETTINGS, ".claude/settings.local.json"][..]
        } else {
            &[".cursor/hooks.json"]
        };
        let project = if plugin.is_none() {
            let settings_root = layouts.iter().find_map(|layout| {
                let root = file.rel.strip_suffix(layout)?;
                if root.is_empty() {
                    Some(root)
                } else {
                    root.strip_suffix('/')
                }
            });
            let prompt_root =
                [".claude/skills/", ".claude/agents/"]
                    .into_iter()
                    .find_map(|layout| {
                        let (root, _) = file.rel.split_once(layout)?;
                        if root.is_empty() {
                            Some(root)
                        } else {
                            root.strip_suffix('/')
                        }
                    });
            settings_root
                .or(prompt_root)
                .filter(|root| ctx.virtual_assets.is_some() || known_checkout(ctx, root))
        } else {
            None
        };
        Self {
            ctx,
            file,
            host,
            plugin,
            project,
        }
    }

    pub(crate) fn finding(
        &self,
        rule: &'static Rule,
        subject: &str,
        message: impl AsRef<str>,
    ) -> Finding {
        Finding::new(
            rule,
            Severity::Warning,
            &self.file.rel,
            format!("{subject}: {}", message.as_ref()),
        )
        .for_host(self.host)
    }

    pub(crate) fn schema(
        &self,
        findings: &mut Vec<Finding>,
        subject: &str,
        message: impl AsRef<str>,
    ) {
        findings.push(self.finding(&WLH001, subject, message));
    }
}

fn known_checkout(ctx: &Context, root: &str) -> bool {
    normalize_from(root, ".git").is_some_and(|marker| {
        plain_metadata(&ctx.root, Path::new(&marker)).is_ok_and(|metadata| {
            metadata.is_some_and(|metadata| metadata.is_file() || metadata.is_dir())
        })
    })
}

pub(crate) fn check(ctx: &Context, findings: &mut Vec<Finding>) {
    for file in &ctx.files {
        for host in SCRIPT_HOSTS
            .iter()
            .copied()
            .filter(|host| ctx.host_reads(host, file))
        {
            if matches!(host, CODEX | ANTIGRAVITY) {
                package_script_checks(ctx, file, host, findings);
                continue;
            }
            let applicable = matches!(file.kind, FileKind::HookConfig | FileKind::HostSettings)
                || (host == CLAUDE
                    && matches!(
                        file.kind,
                        FileKind::PluginManifest
                            | FileKind::MarketplaceManifest
                            | FileKind::ClaudeSkill
                            | FileKind::ClaudeSubagent
                    ));
            if applicable {
                HookFile::new(ctx, file, host).document(findings);
            }
        }
    }
}

/// Keep schema advisories on their existing hosts.
fn package_script_checks(
    ctx: &Context,
    file: &CheckedFile,
    host: &'static str,
    findings: &mut Vec<Finding>,
) {
    if file.kind != FileKind::HookConfig || ctx.discovery.plugin_root(host, &file.rel).is_none() {
        return;
    }
    let mut package = Vec::new();
    HookFile::new(ctx, file, host).document(&mut package);
    findings.extend(
        package
            .into_iter()
            .filter(|finding| [&WLH002, &WLH003].contains(&finding.rule())),
    );
}
