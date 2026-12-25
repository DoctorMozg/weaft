//! Model the trusted Codex project instruction loader.

mod chain;
mod layer;
mod scope;

use crate::context::Context;
use crate::finding::{Finding, Severity};
use crate::hosts::CODEX;
use crate::hosts::rules::{WLB004, WLS005, WLX005};
use crate::rules::codex::chain::Scan;
use crate::rules::codex::scope::Scope;
use crate::spec::{Basis, Example, RuleSpec};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub(crate) const CONFIG: &str = ".codex/config.toml";

pub(crate) const DEFAULT_CAP: usize = 32 * 1024;

const CODEX_SCAN: &str = "version = 1\nhosts = [\"codex\"]\n";

pub(crate) const CHAIN_HELP: &str = "Assumes a trusted project with project_root_markers = [\".git\"]. \
    The budget excludes global ~/.codex instructions and separators. \
    weaft build uses a fixed 32 KiB cap and may disagree.";

pub(crate) const EMITTED_CHAIN_HELP: &str = "Assumes a trusted project. Sizes the chain from the emitted directory. \
    The budget excludes global ~/.codex instructions and separators. \
    weaft build uses a fixed 32 KiB cap and may disagree.";

const LOADER_SOURCE: &str = "https://github.com/openai/codex/blob/ec29bc224d01685e84c0886f2aa2b204bfa5db63/codex-rs/core/src/agents_md.rs";

pub(crate) const CHAIN_SIZE: RuleSpec = RuleSpec {
    rule: &WLB004,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "The selected repo instruction chain loses bytes to Codex's cumulative project document cap.",
    hosts: &[CODEX],
    source: LOADER_SOURCE,
    checked_on: "2026-12-12",
    counterparts: &["WLB003"],
    pass: Example {
        files: &[("AGENTS.md", "keep"), (CONFIG, "project_doc_max_bytes = 4")],
        config: CODEX_SCAN,
    },
    fail: Example {
        files: &[
            ("AGENTS.md", "too large"),
            (CONFIG, "project_doc_max_bytes = 4"),
        ],
        config: CODEX_SCAN,
    },
};

pub(crate) const INVALID_CONFIG: RuleSpec = RuleSpec {
    rule: &WLS005,
    basis: Basis::Recommendation,
    default: Severity::Warning,
    trigger: "A repo .codex/config.toml cannot be read, is invalid TOML, or has an invalid project document cap or fallback list.",
    hosts: &[CODEX],
    source: "https://github.com/openai/codex/pull/8359 (project config layers, ADR-0014 section 2)",
    checked_on: "2026-12-10",
    counterparts: &[],
    pass: Example {
        files: &[("AGENTS.md", "keep"), (CONFIG, "project_doc_max_bytes = 4")],
        config: CODEX_SCAN,
    },
    fail: Example {
        files: &[
            ("AGENTS.md", "keep"),
            (CONFIG, "project_doc_max_bytes = -1"),
        ],
        config: CODEX_SCAN,
    },
};

pub(crate) const UNREADABLE_DOC: RuleSpec = RuleSpec {
    rule: &WLX005,
    basis: Basis::Hard,
    default: Severity::Error,
    trigger: "A Codex project document probe fails (e.g. a looping symlink), or a selected document cannot be read while budget remains; Codex 0.173.0 drops the entire project instruction chain.",
    hosts: &[CODEX],
    source: LOADER_SOURCE,
    checked_on: "2026-12-12",
    counterparts: &[],
    pass: Example {
        files: &[("AGENTS.md", "keep")],
        config: CODEX_SCAN,
    },
    fail: Example {
        files: &[],
        // The text-only harness can induce a metadata error with an overlong component.
        config: concat!(
            "version = 1\nhosts = [\"codex\"]\n[codex]\nproject_doc_fallback_filenames = [\"",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ".md\"]\n",
        ),
    },
};

pub const SPECS: &[RuleSpec] = &[CHAIN_SIZE, INVALID_CONFIG, UNREADABLE_DOC];

/// What the Codex chain checked beyond the ordinary inventory.
#[derive(Default)]
pub(crate) struct Chain {
    /// Documents the loader selected that discovery did not list.
    pub files: BTreeSet<String>,
    /// Unreadable discovery failures that a configured fallback name accounts for.
    pub claimed: BTreeSet<String>,
}

/// Report each selected endpoint's chain and return any additional checked files.
pub fn check(ctx: &Context, cwd: &Path, inputs: &[PathBuf], out: &mut Vec<Finding>) -> Chain {
    if !ctx.hosts.contains(CODEX) {
        return Chain::default();
    }
    let mut scan = Scan {
        ctx,
        scope: Scope::new(ctx, cwd, inputs),
        layers: BTreeMap::new(),
        used_layers: BTreeSet::new(),
        chain_files: BTreeSet::new(),
        claimed: BTreeSet::new(),
    };
    for (directory, has_checked_file) in scan.scope.endpoints() {
        scan.check_directory(&directory, has_checked_file, out);
    }
    scan.report_config_problems(out);
    Chain {
        files: scan.chain_files,
        claimed: scan.claimed,
    }
}
