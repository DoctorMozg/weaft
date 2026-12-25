//! Claude plugin identity, dependency, version and link checks.

mod dependencies;
mod dispatch;
mod links;
mod model;

use crate::context::Context;
use crate::file_kind::FileKind;
use crate::finding::{Finding, Severity};
use crate::hosts::rules::{WLP016, WLP017, WLP018, WLX007};
use crate::rules::plugins::model::Plugins;
use crate::spec::{Basis, Example, RuleSpec};

pub(crate) const HOST: &str = "claude-code";

pub(crate) const MANIFEST: &str = ".claude-plugin/plugin.json";

pub(crate) const MARKET: &str = ".claude-plugin/marketplace.json";

pub(crate) const CHECKED: &str = "2026-12-13";

const SAMPLE: &str = "plugins/sample/.claude-plugin/plugin.json";

const SAMPLE_BODY: &str = r#"{"name":"sample","version":"2.0.0"}"#;

const SAMPLE_MARKET: &str = r#"{"name":"fixture","owner":{"name":"Fixture"},"plugins":[{"name":"sample","source":"./plugins/sample","version":"2.0.0"}]}"#;

pub const SPECS: &[RuleSpec] = &[
    RuleSpec {
        rule: &WLX007,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A literal Claude dispatch names a missing agent in a locally evidenced plugin namespace.",
        hosts: &[HOST],
        source: "https://code.claude.com/docs/en/sub-agents",
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[
                (SAMPLE, SAMPLE_BODY),
                (
                    "plugins/sample/agents/check.md",
                    "---\nname: check\ndescription: Checks files\ntools: ['Agent(sample:check)']\n---\nReview the files.\n",
                ),
            ],
            config: "",
        },
        fail: Example {
            files: &[
                (SAMPLE, SAMPLE_BODY),
                (
                    "plugins/sample/agents/check.md",
                    "---\nname: check\ndescription: Checks files\ntools: ['Agent(sample:missing)']\n---\nReview the files.\n",
                ),
            ],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLP016,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A Claude plugin dispatches to a sibling absent from its dependency declarations, or a declared local dependency is provably unavailable.",
        hosts: &[HOST],
        source: "https://code.claude.com/docs/en/plugins/dependencies",
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(MARKET, SAMPLE_MARKET), (SAMPLE, SAMPLE_BODY)],
            config: "",
        },
        fail: Example {
            files: &[
                (MARKET, SAMPLE_MARKET),
                (SAMPLE, r#"{"name":"sample","dependencies":["missing"]}"#),
            ],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLP017,
        basis: Basis::Hard,
        default: Severity::Warning,
        trigger: "A plugin symlink is broken or a Claude marketplace link resolves outside the copied marketplace boundary.",
        hosts: &[HOST, "cursor", "codex"],
        source: "https://code.claude.com/docs/en/plugins/host-marketplace#share-files-within-a-marketplace-with-symlinks",
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[
                (MARKET, SAMPLE_MARKET),
                (SAMPLE, SAMPLE_BODY),
                ("shared/note.md", "# Shared note\n"),
            ],
            config: "",
        },
        fail: Example {
            files: &[(MARKET, SAMPLE_MARKET), (SAMPLE, SAMPLE_BODY)],
            config: "",
        },
    },
    RuleSpec {
        rule: &WLP018,
        basis: Basis::Recommendation,
        default: Severity::Warning,
        trigger: "A local Claude marketplace entry and its plugin manifest disagree on the version. The authoring profile also checks the marketplace-wide version convention.",
        hosts: &[HOST],
        source: "https://code.claude.com/docs/en/plugins/marketplace-reference#plugin-entries",
        checked_on: CHECKED,
        counterparts: &[],
        pass: Example {
            files: &[(MARKET, SAMPLE_MARKET), (SAMPLE, SAMPLE_BODY)],
            config: "",
        },
        fail: Example {
            files: &[
                (MARKET, SAMPLE_MARKET),
                (SAMPLE, r#"{"name":"sample","version":"1.0.0"}"#),
            ],
            config: "",
        },
    },
];

pub(crate) fn check(ctx: &Context, findings: &mut Vec<Finding>) {
    let plugins = Plugins::collect(ctx);
    plugins.declared(findings);
    for file in ctx.files.iter().filter(|file| {
        ctx.host_reads(HOST, file)
            && matches!(
                file.kind,
                FileKind::ClaudeSubagent | FileKind::ClaudeSkill | FileKind::ClaudeCommand
            )
    }) {
        plugins.dispatch(file, findings);
    }
    plugins.links(findings);
}
