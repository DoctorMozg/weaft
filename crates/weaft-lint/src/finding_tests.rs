use super::{Finding, Severity};
use crate::hosts::rules::WLB001;

#[test]
#[should_panic(expected = "weaft-lint finding rule")]
fn finding_rejects_a_weaft_owned_rule() {
    let _finding = Finding::new(&WLB001, Severity::Warning, "example.md", "warning");
}
