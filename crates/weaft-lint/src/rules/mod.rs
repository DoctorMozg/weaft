//! Lint passes and their rule specs.
//!
//! Other frontmatter rules must skip files whose `frontmatter.error` is set so
//! malformed YAML yields just the parse finding.

mod budget;
mod codex;
mod command_names;
mod content;
mod guidelines;
mod hooks;
mod host_keys;
mod markdown_files;
mod plain_files;
mod plugins;
mod portable;
mod prompt;
mod references;
mod schema;
mod shadowing;
pub mod tables;
mod tools;
mod yaml_parse;

pub(crate) use guidelines::authored_companions;
pub(crate) use markdown_files::authored;
pub(crate) use references::rendered_skill_paths;

use std::path::{Path, PathBuf};

use crate::context::Context;
use crate::finding::Finding;
use crate::spec::RuleSpec;

/// One rule family: the specs it owns and the pass that reports them.
struct Family {
    specs: &'static [&'static [RuleSpec]],
    check: fn(&Context, &mut Vec<Finding>),
    /// Whether the pass also runs on compiler output.
    compiled: bool,
}

/// Families in report order. The Markdown family also drops generic findings that a more specific
/// one replaces, so moving a family across it can change the report.
const FAMILIES: &[Family] = &[
    Family {
        specs: &[yaml_parse::SPECS],
        check: yaml_parse::check,
        compiled: false,
    },
    Family {
        specs: &[schema::SPECS],
        check: schema::check,
        compiled: true,
    },
    Family {
        specs: &[host_keys::SPECS],
        check: host_keys::check,
        compiled: true,
    },
    Family {
        specs: &[shadowing::SPECS],
        check: shadowing::check,
        compiled: false,
    },
    Family {
        specs: &[command_names::SPECS],
        check: command_names::check,
        compiled: true,
    },
    Family {
        specs: &[budget::SPECS],
        check: budget::check,
        compiled: false,
    },
    Family {
        specs: &[portable::SPECS],
        check: portable::check,
        compiled: true,
    },
    Family {
        specs: &[prompt::SPECS],
        check: prompt::check,
        compiled: false,
    },
    Family {
        specs: &[
            content::SPECS,
            tools::SPECS,
            references::SPECS,
            guidelines::SPECS,
        ],
        check: markdown_files::check,
        compiled: true,
    },
    Family {
        specs: &[hooks::SPECS],
        check: hooks::check,
        compiled: true,
    },
    Family {
        specs: &[plugins::SPECS],
        check: plugins::check,
        compiled: true,
    },
];

/// Collect the specs declared by each rule family.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the catalogue drives tests and the rules reference"
    )
)]
pub fn catalogue() -> Vec<&'static RuleSpec> {
    // Codex reports last and returns data, so it sits outside `FAMILIES`.
    FAMILIES
        .iter()
        .flat_map(|family| family.specs.iter().copied())
        .chain([codex::SPECS])
        .flatten()
        .collect()
}

/// Run all rule families over one scan.
pub fn run(ctx: &Context, cwd: &Path, inputs: &[PathBuf]) -> (Vec<Finding>, codex::Chain) {
    let mut findings = Vec::new();
    for family in FAMILIES {
        (family.check)(ctx, &mut findings);
    }
    let chain = codex::check(ctx, cwd, inputs, &mut findings);
    (findings, chain)
}

pub(crate) fn run_embedded(ctx: &Context) -> Vec<Finding> {
    let mut findings = Vec::new();
    for family in FAMILIES.iter().filter(|family| family.compiled) {
        (family.check)(ctx, &mut findings);
    }
    findings.retain(|finding| finding.rule().runs_in_compiler());
    findings
}
