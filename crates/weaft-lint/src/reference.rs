//! Generate the rules reference from the registry and the lint catalogue.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::hosts::rules::{self, Status};
use crate::rules::catalogue;
use crate::spec::{Basis, RuleSpec};

const INTRO: &str = "# Lint rules\n\n\
    The registry lists permanent rule IDs for `weaft` and `weaft-lint`. \
    `Escalates` applies to `--strict` in the owning command. \
    Embedded checks start at warning level in `weaft lint` and do not escalate under compiler strict mode.\n\n\
    `WLS` covers schema checks, `WLH` covers hooks, and `WLG` covers the opt-in `authoring` profile. \
    The `portable` profile uses the `WLA` category.\n\n\
    Regenerate this page with `WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference`.\n\n\
    | ID | Name | Owner | Category | Configurable | Escalates | Status |\n\
    | --- | --- | --- | --- | --- | --- | --- |\n";

const SPEC_HEADER: &str = "\n## weaft-lint rule specs\n\n\
    | ID | Basis | Default | Hosts | Trigger | Source | Checked on | Counterparts |\n\
    | --- | --- | --- | --- | --- | --- | --- | --- |\n";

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
            "| `{}` | {} | `{}` | `{}` | {} | {} | {status} |",
            rule.code(),
            rule.name(),
            rule.owner().as_str(),
            rule.category().prefix(),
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

#[test]
fn rules_reference_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/src/lint-rules.md");
    let expected = render();
    if std::env::var("WEAFT_LINT_BLESS").as_deref() == Ok("1") {
        fs::write(&path, &expected).expect("write docs/src/lint-rules.md");
    }
    let actual = fs::read_to_string(&path).expect("read docs/src/lint-rules.md");
    assert_eq!(
        actual, expected,
        "regenerate docs/src/lint-rules.md with WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference",
    );
}
