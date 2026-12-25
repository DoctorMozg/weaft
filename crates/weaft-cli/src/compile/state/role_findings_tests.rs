use super::RoleFindings;
use weaft_core::diag::Diagnostic;
use weaft_hosts::rules;

fn finding(message: &str, host: &str) -> Diagnostic {
    Diagnostic::warning(&rules::WLC001, message).with_host(host)
}

fn messages(findings: &[Diagnostic]) -> Vec<&str> {
    findings.iter().map(|d| d.message.as_str()).collect()
}

#[test]
fn record_new_skips_findings_already_known() {
    let mut roles = RoleFindings::default();
    roles.record_new([finding("one", "cursor"), finding("one", "cursor")]);
    roles.record_new([finding("one", "cursor"), finding("two", "cursor")]);

    assert_eq!(messages(&roles.into_vec()), ["one", "two"]);
}

#[test]
fn the_same_message_on_another_host_is_a_new_finding() {
    let mut roles = RoleFindings::default();
    roles.record_new([finding("one", "cursor"), finding("one", "codex")]);

    assert_eq!(roles.into_vec().len(), 2);
}

#[test]
fn extend_keeps_duplicates_and_take_empties() {
    let mut roles = RoleFindings::default();
    roles.extend([finding("one", "cursor"), finding("one", "cursor")]);

    assert_eq!(roles.take().len(), 2);
    assert!(roles.take().is_empty());
}
