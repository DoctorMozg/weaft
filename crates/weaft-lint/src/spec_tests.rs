//! Check rule contracts against the actual lint pipeline.

use crate::finding::{Finding, Severity};
use crate::hosts::rules::{self, Category, Owner, Rule, Status, WLP017, WLS004};
use crate::rules::catalogue;
use crate::run::{Options, execute};
use crate::spec::{Basis, Example};
use crate::test_tree::Tree;

/// Run one spec example independently from the other fixtures.
fn run_example(example: &Example, rule: &Rule) -> Vec<Finding> {
    let tree = Tree::new();
    tree.git_dir(".");
    for (path, contents) in example.files {
        tree.file(path, contents);
    }
    if !example.config.is_empty() {
        tree.file("weaft-lint.toml", example.config);
    }
    #[cfg(unix)]
    if rule == &WLP017 {
        tree.symlink("plugins/sample/references/link.md", "shared/note.md");
    }
    let options = Options {
        paths: if rule.category() == Category::Prompt {
            example
                .files
                .iter()
                .map(|(path, _)| (*path).into())
                .collect()
        } else {
            Vec::new()
        },
        root: None,
        profiles: Vec::new(),
        allow_empty: false,
        strict: false,
    };
    execute(&options, tree.path())
        .expect("rule example should lint successfully")
        .findings
}

#[test]
fn yaml_parse_spec_has_hard_basis_and_error_default() {
    let spec = catalogue()
        .into_iter()
        .find(|spec| spec.rule == &WLS004)
        .expect("WLS004 yaml-parse is catalogued");

    assert!(matches!(spec.basis, Basis::Hard));
    assert!(matches!(spec.default, Severity::Error));
}

#[test]
fn rule_examples_match_their_documented_outcomes() {
    for spec in catalogue() {
        if !cfg!(unix) && spec.rule == &WLP017 {
            continue;
        }
        assert!(
            run_example(&spec.pass, spec.rule)
                .iter()
                .all(|finding| finding.rule() != spec.rule),
            "{} emitted a finding for its passing example",
            spec.rule,
        );
        assert!(
            run_example(&spec.fail, spec.rule)
                .iter()
                .any(|finding| finding.rule() == spec.rule),
            "{} emitted no finding for its failing example",
            spec.rule,
        );
    }
}

#[test]
fn rule_specs_have_evidence_and_only_hard_rules_default_to_error() {
    for spec in catalogue() {
        assert!(
            !spec.source.trim().is_empty(),
            "{} lacks a source",
            spec.rule
        );
        assert!(
            !spec.checked_on.trim().is_empty(),
            "{} lacks a checked date",
            spec.rule,
        );
        assert!(
            !matches!(spec.default, Severity::Error) || matches!(spec.basis, Basis::Hard),
            "{} defaults to error without a hard basis",
            spec.rule,
        );
    }
}

/// Live linter rules with no spec yet, each with the reason.
const UNSPECIFIED: &[(&str, &str)] = &[
    (
        "WLC009",
        "no key row is `Rejected` in the table today, so only a unit test reaches the rule",
    ),
    (
        "WLF003",
        "config notices come from the config loader, not a rule family, and are covered by config tests",
    ),
];

#[test]
fn every_live_linter_rule_has_a_spec_or_a_listed_reason() {
    let specs = catalogue();
    let unspecified: Vec<_> = rules::all()
        .iter()
        .filter(|rule| rule.owner() == Owner::WeaftLint && rule.status() == Status::Live)
        .filter(|rule| !specs.iter().any(|spec| spec.rule == **rule))
        .map(|rule| rule.code())
        .collect();
    let listed: Vec<_> = UNSPECIFIED.iter().map(|(code, _)| *code).collect();
    assert_eq!(unspecified, listed);
}
