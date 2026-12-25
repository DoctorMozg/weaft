use super::Selection;
use weaft_core::params::ParamValues;

fn failure(text: &str) -> miette::Report {
    miette::miette!("{text}")
}

#[test]
fn the_latest_outcome_of_a_unit_replaces_the_earlier_one() {
    let mut selection = Selection::default();
    selection.insert_params(0, Err(failure("bad value")));
    selection.insert_params(0, Ok(ParamValues::new()));
    selection.insert_params(1, Ok(ParamValues::new()));
    selection.insert_params(1, Err(failure("bad value")));

    assert!(selection.take_error(0).is_none());
    assert!(selection.take_params(0).is_some());
    assert!(selection.take_params(1).is_none());
    assert_eq!(selection.take_error(1).unwrap().to_string(), "bad value");
}

#[test]
fn taking_consumes_the_entry() {
    let mut selection = Selection::default();
    selection.insert_params(3, Ok(ParamValues::new()));
    selection.insert_params(4, Err(failure("boom")));

    assert!(selection.take_params(3).is_some());
    assert!(selection.take_params(3).is_none());
    assert!(selection.take_error(4).is_some());
    assert!(!selection.has_errors());
}

#[test]
fn failures_come_back_in_unit_order() {
    let mut selection = Selection::default();
    selection.insert_params(5, Err(failure("fifth")));
    selection.insert_params(2, Err(failure("second")));
    selection.insert_params(9, Err(failure("ninth")));

    assert_eq!(selection.pop_first_error().unwrap().to_string(), "second");
    let rest: Vec<_> = selection
        .take_errors()
        .into_iter()
        .map(|error| error.to_string())
        .collect();
    assert_eq!(rest, ["fifth", "ninth"]);
    assert!(selection.pop_first_error().is_none());
}
