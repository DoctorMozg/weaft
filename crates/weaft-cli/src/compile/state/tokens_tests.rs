use super::{TokenState, retain_dependency_parameter_error};
use weaft_core::diag::WeftError;

fn failure(text: &str) -> miette::Report {
    miette::miette!("{text}")
}

#[test]
fn finish_keeps_only_relevant_plugins_that_publish() {
    let mut tokens = TokenState::default();
    tokens.mark_relevant("alpha");
    tokens.mark_relevant("beta");
    tokens.block_package("alpha");

    let (relevant, gates, _) = tokens.finish(|name| name == "alpha");

    assert_eq!(relevant.into_iter().collect::<Vec<_>>(), ["alpha"]);
    assert!(gates.packages.contains("alpha"));
    assert!(!gates.host_blocked);
}

#[test]
fn the_first_parameter_failure_of_a_unit_wins() {
    let mut tokens = TokenState::default();
    tokens.record_parameter_error(1, || failure("first"));
    tokens.record_parameter_error(1, || failure("second"));
    tokens.record_parameter_error(0, || failure("other unit"));

    let (_, _, errors) = tokens.finish(|_| true);

    let texts: Vec<_> = errors.values().map(ToString::to_string).collect();
    assert_eq!(texts, ["other unit", "first"]);
}

#[test]
fn hook_errors_are_taken_once() {
    use weaft_core::diag::Diagnostic;
    use weaft_hosts::rules;

    let mut tokens = TokenState::default();
    assert!(!tokens.has_hook_errors());
    tokens.extend_hook_errors([Diagnostic::error(&rules::WLH006, "bad hook")]);
    assert!(tokens.has_hook_errors());

    let taken = tokens.take_hook_errors();

    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].message, "bad hook");
    assert!(!tokens.has_hook_errors());
}

#[test]
fn an_unrelated_error_is_not_a_dependency_parameter_failure() {
    let mut tokens = TokenState::default();
    let error = WeftError::MissingManifest("/r".into());

    assert!(!retain_dependency_parameter_error(
        Some(&mut tokens),
        &error
    ));
    assert!(!retain_dependency_parameter_error(None, &error));
    assert!(tokens.finish(|_| true).2.is_empty());
}
