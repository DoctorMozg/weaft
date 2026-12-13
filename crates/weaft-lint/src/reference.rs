//! Generate the rules reference from the registry and the lint catalogue.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::hosts::rules::{self, Rule, Status};
use crate::rules::catalogue;
use crate::spec::{Basis, RuleSpec};

const INTRO: &str = "# Lint rules\n\n\
    <!-- Regenerate with WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference. -->\n\n\
    Find the ID from your diagnostic to see what it checks and how to address it.\n\
    `weaft lint` checks source projects and runs selected checks on compiled files.\n\
    `weaft-lint` checks host files and explicit prompts.\n\n\
    `Compiler lint` indicates which rules are in scope for `weaft lint`.\n\
    `Escalates` applies to `--strict` in the owning command. Embedded checks start\n\
    as warnings and keep that level under compiler strict mode.\n\
    The `portable` profile uses `WLA` and the `authoring` profile uses `WLG`.\n\
    See [Lint configuration](lint-config.md) for source project settings.\n\n\
    | ID | Name | Owner | Category | Compiler lint | Configurable | Escalates | Status |\n\
    | --- | --- | --- | --- | --- | --- | --- | --- |\n";

const SPEC_HEADER: &str = "\n## weaft-lint rule specs\n\n\
    | ID | Basis | Default | Hosts | Trigger | Source | Checked on | Counterparts |\n\
    | --- | --- | --- | --- | --- | --- | --- | --- |\n";

const RULES_CHAPTER: &str = "- [Lint rules](./lint-rules.md)\n";

fn rule_path(rule: &Rule) -> String {
    format!("rules/{}.md", rule.code().to_ascii_lowercase())
}

/// Render the registry and the available specs in registry order.
fn render() -> String {
    let specs = catalogue();
    let mut page = String::from(INTRO);
    for rule in rules::all() {
        let status = match rule.status() {
            Status::Live => "live".to_owned(),
            Status::Retired => "retired".to_owned(),
            Status::Redirect(target) => format!("redirect to {target}"),
        };
        writeln!(
            page,
            "| [`{}`]({}) | {} | `{}` | `{}` | {} | {} | {} | {status} |",
            rule.code(),
            rule_path(rule),
            rule.name(),
            rule.owner().as_str(),
            rule.category().prefix(),
            rule.runs_in_compiler(),
            rule.configurable(),
            rule.escalates(),
        )
        .expect("writing text to a String is infallible");
    }

    page.push_str(SPEC_HEADER);
    for rule in rules::all() {
        if let Some(spec) = specs.iter().find(|spec| spec.rule == *rule) {
            write_spec(&mut page, spec);
        }
    }
    page
}

/// Append the evidence for one rule.
fn write_spec(page: &mut String, spec: &RuleSpec) {
    let basis = match spec.basis {
        Basis::Hard => "hard",
        Basis::Recommendation => "recommendation",
        Basis::Heuristic => "heuristic",
        Basis::Convention => "convention",
    };
    writeln!(
        page,
        "| `{}` | {basis} | {} | {} | {} | {} | {} | {} |",
        spec.rule.code(),
        spec.default.as_str(),
        spec.hosts.join(", "),
        spec.trigger.replace('|', "\\|"),
        spec.source.replace('|', "\\|"),
        spec.checked_on,
        spec.counterparts.join(", "),
    )
    .expect("writing text to a String is infallible");
}

fn render_summary(summary: &str) -> String {
    let (before, after) = summary
        .split_once(RULES_CHAPTER)
        .expect("SUMMARY.md contains the lint rules chapter");
    let existing_children = after
        .split_inclusive('\n')
        .take_while(|line| line.starts_with("  - "))
        .map(str::len)
        .sum::<usize>();
    let mut summary = format!("{before}{RULES_CHAPTER}");
    for rule in rules::all() {
        writeln!(
            summary,
            "  - [{} ({})](./{})",
            rule.name(),
            rule.code(),
            rule_path(rule),
        )
        .expect("writing text to a String is infallible");
    }
    summary.push_str(&after[existing_children..]);
    summary
}

#[test]
fn rules_reference_is_current() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/src");
    if std::env::var("WEAFT_LINT_BLESS").as_deref() == Ok("1") {
        let summary = fs::read_to_string(docs.join("SUMMARY.md")).expect("read SUMMARY.md");
        fs::write(docs.join("SUMMARY.md"), render_summary(&summary)).expect("write SUMMARY.md");
        fs::write(docs.join("lint-rules.md"), render()).expect("write lint-rules.md");
    }

    let summary = fs::read_to_string(docs.join("SUMMARY.md")).expect("read SUMMARY.md");
    let index = fs::read_to_string(docs.join("lint-rules.md")).expect("read lint-rules.md");
    let regenerate = "Run WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference";
    assert_eq!(index, render(), "Lint rule index changed. {regenerate}");
    assert_eq!(
        summary,
        render_summary(&summary),
        "Lint rule chapters changed. {regenerate}"
    );

    for rule in rules::all() {
        let path = docs.join(rule_path(rule));
        let page = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("Cannot read {}: {error}", path.display()));
        let title = format!("# {} ({})", rule.name(), rule.code());
        assert_eq!(
            page.lines().next(),
            Some(title.as_str()),
            "Invalid title for {rule}"
        );
        assert!(
            page.lines().any(|line| line == "## Example"),
            "Missing example for {rule}"
        );
    }
}
